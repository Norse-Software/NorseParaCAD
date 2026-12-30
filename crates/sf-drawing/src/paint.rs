//! Painting a sheet: the same routine for the screen, the PDF, the SVG and the picture. It makes
//! a [`Scene`]; whatever is to be drawn on is handed the scene.
//!
//! Everything works in sheet millimetres with Y up, the way paper does. Where the old program
//! worked out a shape on the device (arrow heads, balloons), it is worked out the same way here,
//! on a device whose Y runs down, so the corners come out the same.

use indexmap::IndexMap;
use sf_assembly::Row;

use crate::fields::{Context, properties_for, resolve_field};
use crate::generate::State;
use crate::layout::scale_text;
use crate::model::{
    ANGULAR, Annotation, BALLOON, CENTRE_MARK, CENTRELINE, DETAIL, DIAMETER, Drawing, LEADER,
    LINEAR, NOTE, ORDINATE, PartsList, RADIUS, SECTION, Sheet, Style, Table, View,
};
use crate::projection::{BREAK, HIDDEN, OUTLINE, Projection, SMOOTH, VISIBLE};
use crate::scene::{Item, Pen, Pt, Scene};
use crate::symbols::{self, Prim};
use crate::text::text_width;

pub const PAPER: &str = "#ffffff";
/// What is picked on a sheet gets a colour of its own, dark enough to read on white.
pub const SELECTED: &str = "#5b6b7d";
pub const PAPER_EDGE: &str = "#b8bec6";
pub const SICK: &str = "#c8501e";
pub const STALE: &str = "#b08000";

/// Hidden first, so a visible line drawn over one wins.
const DRAW_ORDER: [&str; 7] = [
    HIDDEN,
    crate::threads::THREAD_HIDDEN,
    SMOOTH,
    crate::threads::THREAD,
    OUTLINE,
    VISIBLE,
    BREAK,
];

/// What to paint besides the sheet itself.
#[derive(Debug, Clone, Default)]
pub struct PaintOptions {
    /// The sheet of paper under it (the screen wants it, a file does not).
    pub with_paper: bool,
    /// Ids of views, notes and parts lists to show picked.
    pub selection: Vec<i64>,
    /// The extras for the screen: a place where a view could not be drawn, the frame round a
    /// picked view.
    pub on_screen: bool,
}

/// A parts list's column heading.
fn column_name(column: &str) -> String {
    match column {
        "item" => "ITEM",
        "qty" => "QTY",
        "part_number" => "PART NUMBER",
        "description" => "DESCRIPTION",
        "material" => "MATERIAL",
        "mass" => "MASS",
        other => return other.to_uppercase(),
    }
    .to_owned()
}

/// What a row answers to for a column.
pub fn row_value(row: &Row, column: &str) -> String {
    match column {
        "item" => row.item.to_string(),
        "qty" => row.quantity.to_string(),
        "part_number" => row.part_number.clone(),
        "description" => row.description.clone(),
        "material" => row.material.clone(),
        "mass" => row.mass.clone(),
        "key" => row.key.clone(),
        "path" => row.path.clone(),
        "quantity" => row.quantity.to_string(),
        "occurrences" => format!(
            "[{}]",
            row.occurrences
                .iter()
                .map(i64::to_string)
                .collect::<Vec<_>>()
                .join(", ")
        ),
        _ => String::new(),
    }
}

/// The room a title block field has to write in, in millimetres: from where it starts to the
/// next vertical line of the block (or the block's edge) on the side it runs to, less a margin.
/// A field that is centred has the room of the nearer side twice over.
fn cell_room(block: &crate::model::TitleBlock, item: &crate::model::TextField) -> f64 {
    const MARGIN: f64 = 1.0;
    let probe = item.y + 0.5 * item.height;
    let mut right = block.width;
    let mut left = 0.0_f64;
    for l in &block.lines {
        let upright = (l[0] - l[2]).abs() < 1e-9;
        if !upright || probe < l[1].min(l[3]) || probe > l[1].max(l[3]) {
            continue;
        }
        if l[0] > item.x + 1e-6 {
            right = right.min(l[0]);
        } else if l[0] < item.x - 1e-6 {
            left = left.max(l[0]);
        }
    }
    let room = match item.align.as_str() {
        "right" => item.x - left,
        "centre" | "center" => 2.0 * (item.x - left).min(right - item.x),
        _ => right - item.x,
    };
    (room - MARGIN).max(1.0)
}

/// Words that have to fit `room` millimetres: at their own height if they do, else in smaller
/// letters (not below 55 % of it, which is still legible), else cut short with an ellipsis.
fn fit_to_cell(text: &str, room: f64, height: f64, bold: bool) -> (String, f64) {
    use crate::text::text_width;
    if text_width(text, height, bold) <= room {
        return (text.to_owned(), height);
    }
    let smallest = height * 0.55;
    // (a hair under, so that rounding cannot leave it a hair too wide)
    let shrunk = (height * room / text_width(text, height, bold) * 0.999).max(smallest);
    if text_width(text, shrunk, bold) <= room {
        return (text.to_owned(), shrunk);
    }
    let mut chars: Vec<char> = text.chars().collect();
    while chars.len() > 1 {
        chars.pop();
        let cut = format!("{}\u{2026}", chars.iter().collect::<String>().trim_end());
        if text_width(&cut, smallest, bold) <= room {
            return (cut, smallest);
        }
    }
    (chars.iter().collect::<String>(), smallest)
}

/// Cut text that will not fit its column, rather than let it run over. A rough average width
/// per character is enough: the point is to keep a long description out of the next column.
fn elide(text: &str, width_mm: f64, height_mm: f64) -> String {
    if text.is_empty() {
        return String::new();
    }
    let per = height_mm * 0.58;
    let room = ((width_mm / per) as i64).max(1) as usize;
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= room {
        text.to_owned()
    } else {
        let keep = room.saturating_sub(1).max(1);
        format!("{}…", chars[..keep].iter().collect::<String>())
    }
}

/// The dash pattern of an exploded-view trail, as multiples of the line width.
pub const TRAIL_DASH: [f64; 2] = [8.0, 4.0];
/// How far past the end of a trail its step number stands, in millimetres.
pub const TRAIL_NUMBER_GAP: f64 = 3.0;

struct Painter<'a> {
    doc: &'a Drawing,
    state: &'a State,
    h: f64,
    items: Vec<Item>,
    pen: Pen,
    brush: Option<String>,
    /// Where the symbols were drawn (see [`crate::scene::Mark`]).
    marks: Vec<crate::scene::Mark>,
}

fn lower(c: &str) -> String {
    c.to_lowercase()
}

impl Painter<'_> {
    fn style(&self, name: &str) -> Style {
        self.doc.styles.get(name).cloned().unwrap_or_default()
    }

    /// Sheet millimetres to the device (Y down), and back.
    fn dev(&self, x: f64, y: f64) -> Pt {
        (x, self.h - y)
    }

    fn sh(&self, d: Pt) -> Pt {
        (d.0, self.h - d.1)
    }

    fn pen_of(&self, style: &Style, dash: Vec<f64>, colour: Option<&str>) -> Pen {
        Pen {
            width: style.line_width,
            colour: lower(colour.unwrap_or(&style.colour)),
            // a style with a line type draws its broken lines with its own pattern
            dash: crate::standards::style_dash(style, dash),
        }
    }

    fn set_pen(&mut self, pen: Pen) {
        self.pen = pen;
    }

    // -- the drawing calls, each recording the pen and brush it is made with

    fn line_dev(&mut self, a: Pt, b: Pt) {
        let (a, b) = (self.sh(a), self.sh(b));
        self.items.push(Item::Line {
            a,
            b,
            pen: self.pen.clone(),
        });
    }

    /// `drawRect(QRectF(a.x, a.y, b.x - a.x, b.y - a.y))` between two device corners.
    fn rect_dev(&mut self, a: Pt, b: Pt) {
        let (w, hgt) = (b.0 - a.0, b.1 - a.1);
        let (pa, pb) = (self.sh(a), self.sh((a.0 + w, a.1 + hgt)));
        self.items.push(Item::Rect {
            a: pa,
            b: pb,
            pen: self.pen.clone(),
            brush: self.brush.clone(),
        });
    }

    fn path_dev(&mut self, points: &[Pt]) {
        let points = points.iter().map(|d| self.sh(*d)).collect();
        self.items.push(Item::Path {
            points,
            pen: self.pen.clone(),
            brush: self.brush.clone(),
        });
    }

    fn polygon_dev(&mut self, points: &[Pt]) {
        let points = points.iter().map(|d| self.sh(*d)).collect();
        self.items.push(Item::Polygon {
            points,
            pen: self.pen.clone(),
            brush: self.brush.clone(),
        });
    }

    fn ellipse_dev(&mut self, centre: Pt, r: f64) {
        let centre = self.sh(centre);
        self.items.push(Item::Ellipse {
            centre,
            rx: r,
            ry: r,
            pen: self.pen.clone(),
            brush: self.brush.clone(),
        });
    }

    /// Text by its baseline-left corner in sheet millimetres; the colour of the pen when none is given.
    #[allow(clippy::too_many_arguments)]
    fn text(
        &mut self,
        text: &str,
        x: f64,
        y: f64,
        height: f64,
        bold: bool,
        align: &str,
        colour: Option<&str>,
    ) {
        if text.is_empty() {
            return;
        }
        let colour = lower(colour.unwrap_or(&self.pen.colour));
        self.items.push(Item::Text {
            text: text.to_owned(),
            at: (x, y),
            height,
            bold,
            align: align.to_owned(),
            colour,
        });
    }

    /// A head on a line ending at `tip`, pointing along (dx, dy), `size` long and a third as wide.
    fn arrow_head(&mut self, tip: Pt, dx: f64, dy: f64, size: f64) {
        let length = dx.hypot(dy);
        if length < 1e-9 {
            return;
        }
        // the drawing's arrowhead (`crate::standards`): filled, open, strokes or a dot
        let Some(shape) = crate::standards::arrow_shape(self.doc, tip, dx, dy, size) else {
            return;
        };
        match shape {
            crate::standards::ArrowShape::Closed { points, filled } => {
                self.brush = filled.then(|| self.pen.colour.clone());
                self.polygon_dev(&points);
            }
            crate::standards::ArrowShape::Strokes(strokes) => {
                for (a, b) in strokes {
                    self.line_dev(a, b);
                }
            }
            crate::standards::ArrowShape::Dot { centre, radius } => {
                self.brush = Some(self.pen.colour.clone());
                self.ellipse_dev(centre, radius);
            }
        }
        self.brush = None;
    }

    // -- the sheet

    fn paper(&mut self, width: f64, height: f64) {
        let a = self.dev(0.0, height);
        let b = self.dev(width, 0.0);
        let (pa, pb) = (self.sh(a), self.sh((a.0 + (b.0 - a.0), a.1 + (b.1 - a.1))));
        self.items.push(Item::FillRect {
            a: pa,
            b: pb,
            colour: PAPER.to_owned(),
        });
        self.pen = Pen {
            width: 1.0,
            colour: PAPER_EDGE.to_owned(),
            dash: vec![],
        };
        self.brush = None;
        self.rect_dev(a, b);
    }

    fn border(&mut self, sheet: &Sheet, width: f64, height: f64) {
        let Some(border) = self.doc.borders.get(&sheet.border) else {
            return;
        };
        let style = self.style("border");
        self.pen = self.pen_of(&style, vec![], None);
        self.brush = None;
        let (x0, y0, x1, y1) = border.frame(width, height);
        let (a, b) = (self.dev(x0, y1), self.dev(x1, y0));
        self.rect_dev(a, b);
        if !border.zones {
            return;
        }
        // zone letters up the sides and numbers along the top and bottom, the way a big sheet is
        // referred to over the phone
        let count = |span: f64| (((span / 105.0).floor() as i64).max(1)) as usize;
        let (columns, rows) = (count(x1 - x0), count(y1 - y0));
        for i in 0..columns {
            let cx = x0 + (x1 - x0) * (i as f64 + 0.5) / columns as f64;
            for cy in [y1 + border.zone_size / 2.0, y0 - border.zone_size / 2.0] {
                self.text(&(i + 1).to_string(), cx, cy, 2.5, false, "centre", None);
            }
        }
        for j in 0..rows {
            let cy = y0 + (y1 - y0) * (j as f64 + 0.5) / rows as f64;
            let letter = char::from(b'A' + u8::try_from(j).unwrap_or(0)).to_string();
            for cx in [x0 - border.zone_size / 2.0, x1 + border.zone_size / 2.0] {
                self.text(&letter, cx, cy, 2.5, false, "centre", None);
            }
        }
    }

    fn title_block(
        &mut self,
        sheet: &Sheet,
        width: f64,
        height: f64,
        values: &IndexMap<String, String>,
    ) {
        let Some(block) = self.doc.title_blocks.get(&sheet.title_block) else {
            return;
        };
        let (x1, y0) = match self.doc.borders.get(&sheet.border) {
            Some(b) => {
                let f = b.frame(width, height);
                (f.2, f.1)
            }
            None => (width - 10.0, 10.0),
        };
        let origin = (x1 - block.width, y0);
        let style = self.style("border");
        self.pen = self.pen_of(&style, vec![], None);
        for l in &block.lines {
            let a = self.dev(origin.0 + l[0], origin.1 + l[1]);
            let b = self.dev(origin.0 + l[2], origin.1 + l[3]);
            self.line_dev(a, b);
        }
        let text_style = self.style("text");
        self.pen = Pen {
            width: 1.0,
            colour: lower(&text_style.colour),
            dash: vec![],
        };
        for item in &block.fields {
            let content = resolve_field(item, values, Some(sheet));
            if content.is_empty() {
                continue;
            }
            // what a cell holds is kept inside it: smaller letters first, then cut short
            let room = cell_room(block, item);
            let (content, height) = fit_to_cell(&content, room, item.height, item.bold);
            self.text(
                &content,
                origin.0 + item.x,
                origin.1 + item.y,
                height,
                item.bold,
                &item.align,
                None,
            );
        }
    }

    // -- views

    fn view(&mut self, sheet: &Sheet, view: &View, selected: bool, on_screen: bool) {
        let vs = self.state.get(&view.id);
        let projection = vs.and_then(|s| s.projection.as_ref());
        let stale = vs.is_some_and(|s| s.stale);
        let Some(projection) = projection.filter(|p| !p.lines.is_empty()) else {
            if on_screen {
                let error = vs.map(|s| s.error.clone()).unwrap_or_default();
                self.placeholder(view, &error);
            }
            return;
        };

        // what a broken-out section covers is not drawn under it
        let covered;
        let projection = match crate::fx::covered_lines(sheet, view, self.state) {
            Some(lines) => {
                covered = Projection {
                    lines,
                    ..projection.clone()
                };
                &covered
            }
            None => projection,
        };
        // the shaded faces go first, then the fill, so every edge is drawn over them
        self.shade(view, projection);
        self.hatch(view, projection, stale);

        let look = crate::viewstyle::ViewStyle::of(view);
        for kind in DRAW_ORDER {
            let lines = projection.of_kind(kind);
            if lines.is_empty() {
                continue;
            }
            let (name, dashed) = match kind {
                HIDDEN => ("hidden", true),
                // the view may leave its cosmetic threads or tangent edges out, or draw them
                // another way (`crate::viewstyle`)
                crate::threads::THREAD_HIDDEN | crate::threads::THREAD if !look.draws_threads() => {
                    continue;
                }
                SMOOTH => look.tangent_pen(),
                // a cosmetic thread: the thin pen, dashed where it is hidden
                crate::threads::THREAD_HIDDEN => ("smooth", true),
                BREAK | crate::threads::THREAD => ("smooth", false),
                OUTLINE => ("outline", false),
                _ => ("visible", false),
            };
            let style = self.style(name);
            let colour = stale.then_some(STALE);
            let pen = self.pen_of(&style, if dashed { vec![4.0, 3.0] } else { vec![] }, colour);
            self.set_pen(pen);
            self.brush = None;
            for line in lines {
                let pts: Vec<Pt> = line
                    .points
                    .iter()
                    .map(|q| self.dev(view.x + q.0, view.y + q.1))
                    .collect();
                self.path_dev(&pts);
            }
        }

        self.trails(view, projection, stale);
        if view.kind == SECTION && view.cut.len() >= 4 {
            self.cut_line(sheet, view);
        }
        if view.kind == DETAIL && view.centre.len() >= 2 {
            self.detail_circle(sheet, view);
        }
        self.view_label(sheet, view, projection);
        if crate::flatview::is_flat(view) {
            self.left_out(sheet, view, projection);
        }
        if selected && on_screen {
            self.highlight(view, Some(projection));
        }
    }

    /// The faces of a shaded view, each painted flat, the farthest first.
    /// The dashed paths of the steps of an exploded view, each with its step number just past the
    /// end where the component stops.
    fn trails(&mut self, view: &View, projection: &Projection, stale: bool) {
        if projection.trails.is_empty() {
            return;
        }
        let style = self.style("smooth");
        let colour = stale.then_some(STALE);
        let pen = self.pen_of(&style, TRAIL_DASH.to_vec(), colour);
        let text = self.style("text");
        for t in &projection.trails {
            self.set_pen(pen.clone());
            self.brush = None;
            let a = self.dev(view.x + t.from.0, view.y + t.from.1);
            let b = self.dev(view.x + t.to.0, view.y + t.to.1);
            self.line_dev(a, b);
            // the number stands beside the end, on the side the path runs to
            let (dx, dy) = (t.to.0 - t.from.0, t.to.1 - t.from.1);
            let l = dx.hypot(dy);
            let (ux, uy) = if l < 1e-9 {
                (0.0, 1.0)
            } else {
                (dx / l, dy / l)
            };
            let (x, y) = (
                view.x + t.to.0 + ux * TRAIL_NUMBER_GAP,
                view.y + t.to.1 + uy * TRAIL_NUMBER_GAP,
            );
            self.text(
                &t.step.to_string(),
                x,
                y - 0.35 * text.text_height,
                text.text_height,
                false,
                "centre",
                Some(colour.unwrap_or(&text.colour)),
            );
        }
    }

    fn shade(&mut self, view: &View, projection: &Projection) {
        for s in &projection.shade {
            let grey = crate::fx::grey(s.level);
            // (a hairline of the same grey closes the seams between neighbouring faces)
            self.set_pen(Pen {
                width: 0.05,
                colour: grey.clone(),
                dash: vec![],
            });
            self.brush = Some(grey);
            let pts: Vec<Pt> = s
                .points
                .iter()
                .map(|q| self.dev(view.x + q.0, view.y + q.1))
                .collect();
            self.polygon_dev(&pts);
        }
        self.brush = None;
    }

    /// Fill the faces a section cut through. Where the lines go is worked out in `hatch_lines`,
    /// so the screen, the PDF and the DXF fill a face with the same lines.
    fn hatch(&mut self, view: &View, projection: &Projection, stale: bool) {
        // each separate cut region with its own pattern, angle and spacing (`crate::viewstyle`)
        let fills = crate::viewstyle::fills(view, projection);
        if fills.is_empty() {
            return;
        }
        let style = self.style("hatch");
        let colour = lower(if stale { STALE } else { &style.colour });
        let solid: Vec<&Vec<(f64, f64)>> = fills.iter().flat_map(|f| f.solid.iter()).collect();
        if !solid.is_empty() {
            // (a closed path ends where it began: a loop that does not already is closed)
            let shapes: Vec<Vec<Pt>> = solid
                .iter()
                .map(|l| {
                    let mut pts: Vec<Pt> = (*l).clone();
                    if pts.first() != pts.last() {
                        pts.push(pts[0]);
                    }
                    pts.iter()
                        .map(|q| {
                            let d = self.dev(view.x + q.0, view.y + q.1);
                            self.sh(d)
                        })
                        .collect()
                })
                .collect();
            self.items.push(Item::FillPath {
                loops: shapes,
                colour: colour.clone(),
                odd_even: true,
            });
        }
        let pen = self.pen_of(&style, vec![], Some(&colour));
        self.set_pen(pen);
        for (a, b) in fills.iter().flat_map(|f| f.lines.iter()) {
            let (da, db) = (
                self.dev(view.x + a.0, view.y + a.1),
                self.dev(view.x + b.0, view.y + b.1),
            );
            self.line_dev(da, db);
        }
        // a dot is a small round blot the width of the hatch pen
        let dots: Vec<&(f64, f64)> = fills.iter().flat_map(|f| f.dots.iter()).collect();
        if !dots.is_empty() {
            self.brush = Some(colour.clone());
            for q in dots {
                let d = self.dev(view.x + q.0, view.y + q.1);
                self.ellipse_dev(d, (style.line_width * 1.2).max(0.15));
            }
            self.brush = None;
        }
    }

    /// A view that could not be drawn still has to be findable and movable.
    fn placeholder(&mut self, view: &View, error: &str) {
        self.pen = Pen {
            width: 1.2,
            colour: SICK.to_owned(),
            dash: vec![4.0, 2.0],
        };
        self.brush = None;
        let half = 20.0;
        let (a, b) = (
            self.dev(view.x - half, view.y + half),
            self.dev(view.x + half, view.y - half),
        );
        self.rect_dev(a, b);
        let text = if error.is_empty() { "not drawn" } else { error };
        self.text(text, view.x, view.y, 3.0, false, "centre", Some(SICK));
    }

    fn highlight(&mut self, view: &View, projection: Option<&Projection>) {
        let b = projection.map_or((-20.0, -20.0, 20.0, 20.0), |p| p.bounds);
        self.pen = Pen {
            width: 1.4,
            colour: SELECTED.to_owned(),
            dash: vec![4.0, 2.0],
        };
        self.brush = None;
        let pad = 3.0;
        let (a, c) = (
            self.dev(view.x + b.0 - pad, view.y + b.3 + pad),
            self.dev(view.x + b.2 + pad, view.y + b.1 - pad),
        );
        self.rect_dev(a, c);
    }

    /// How far below a view its own annotations reach, in view millimetres.
    fn lowest(&self, sheet: &Sheet, view: &View, projection: &Projection) -> f64 {
        let mut floor = projection.bounds.1;
        for note in sheet.annotations_for(view.id) {
            let oy = note.offset.get(1).copied().unwrap_or(0.0);
            let oy = if note.offset.is_empty() { 0.0 } else { oy };
            for p in &note.points {
                if p.len() >= 2 {
                    floor = floor.min(p[1] + oy);
                }
            }
        }
        floor
    }

    fn view_label(&mut self, sheet: &Sheet, view: &View, projection: &Projection) {
        if !view.label_visible && !view.scale_visible {
            return;
        }
        let style = self.style("text");
        // A label belongs under the view, and so does a dimension dragged down there. Whoever is
        // lower wins the space and the label steps below it.
        let mut y =
            (view.y + projection.bounds.1).min(self.lowest(sheet, view, projection) + view.y) - 6.0;
        if view.label_visible && (view.kind == SECTION || view.kind == DETAIL) {
            self.text(
                &view.label(),
                view.x,
                y,
                5.0,
                true,
                "centre",
                Some(&style.colour),
            );
            y -= 6.0;
        } else if view.label_visible && !view.name.is_empty() {
            self.text(
                &view.name.clone(),
                view.x,
                y,
                3.5,
                false,
                "centre",
                Some(&style.colour),
            );
            y -= 5.0;
        }
        if view.scale_visible {
            let scale = self.doc.view_scale(sheet, view);
            self.text(
                &scale_text(scale),
                view.x,
                y,
                3.0,
                false,
                "centre",
                Some(&style.colour),
            );
        }
    }

    /// What a flat pattern leaves out, written under the view on the paper itself: a shop that
    /// cuts from the sheet has nothing else to read it from.
    fn left_out(&mut self, sheet: &Sheet, view: &View, projection: &Projection) {
        const WIDTH: usize = 60;
        let mut y = (view.y + projection.bounds.1)
            .min(self.lowest(sheet, view, projection) + view.y)
            - 17.0;
        for w in &projection.warnings {
            let mut line = "NOTE:".to_owned();
            for word in w.split_whitespace() {
                if line.chars().count() + word.chars().count() >= WIDTH {
                    self.text(&line, view.x, y, 2.5, false, "centre", Some(SICK));
                    y -= 4.0;
                    line.clear();
                }
                if !line.is_empty() {
                    line.push(' ');
                }
                line.push_str(word);
            }
            self.text(&line, view.x, y, 2.5, false, "centre", Some(SICK));
            y -= 5.0;
        }
    }

    /// The A-A line drawn across the parent, with its arrows.
    fn cut_line(&mut self, sheet: &Sheet, view: &View) {
        let Some(parent) = sheet.view(view.parent) else {
            return;
        };
        let mut style = self.style("section");
        // one that no longer goes with the model says so
        let warn = crate::follow::view_why(view).map(|_| SICK);
        if let Some(c) = warn {
            c.clone_into(&mut style.colour);
        }
        let pen = self.pen_of(&style, vec![10.0, 3.0, 2.0, 3.0], warn);
        self.set_pen(pen);
        self.brush = None;
        let [x1, y1, x2, y2] = [view.cut[0], view.cut[1], view.cut[2], view.cut[3]];
        let a = self.dev(parent.x + x1, parent.y + y1);
        let b = self.dev(parent.x + x2, parent.y + y2);
        self.line_dev(a, b);
        let pen = self.pen_of(&style, vec![], warn);
        self.set_pen(pen);
        // The arrows point the way the section looks, square to the cut line: towards the half of
        // the model that is kept. Walking along the cut line, that is on the right-hand side.
        let (ax, ay) = (b.0 - a.0, b.1 - a.1);
        let length = ax.hypot(ay);
        let (along_x, along_y) = if length < 1e-9 {
            (1.0, 0.0)
        } else {
            (ax / length, ay / length)
        };
        // (on the device, y runs down: the right-hand side of a walk to the right is down)
        let (dx, dy) = (-along_y, along_x);
        let size = style.arrow_size * 1.6;
        for point in [a, b] {
            // a short shaft out from the end of the cut line, the head at its far end
            let tip = (point.0 + dx * size * 1.5, point.1 + dy * size * 1.5);
            self.line_dev(point, tip);
            self.arrow_head(tip, dx, dy, size);
        }
        if !view.letter.is_empty() {
            // (the letter stands on the side the arrow does not point to)
            let below = dy < -0.5;
            for point in [a, b] {
                let s = self.sh(point);
                self.text(
                    &view.letter,
                    s.0,
                    if below { s.1 - 4.0 - 5.0 } else { s.1 + 4.0 },
                    5.0,
                    true,
                    "centre",
                    Some(&style.colour),
                );
            }
        }
    }

    fn detail_circle(&mut self, sheet: &Sheet, view: &View) {
        let Some(parent) = sheet.view(view.parent) else {
            return;
        };
        let mut style = self.style("section");
        // one that no longer goes with the model says so
        let warn = crate::follow::view_why(view).map(|_| SICK);
        if let Some(c) = warn {
            c.clone_into(&mut style.colour);
        }
        let pen = self.pen_of(&style, vec![4.0, 2.0], warn);
        self.set_pen(pen);
        self.brush = None;
        let centre = self.dev(parent.x + view.centre[0], parent.y + view.centre[1]);
        self.ellipse_dev(centre, view.radius);
        if !view.letter.is_empty() {
            self.text(
                &view.letter,
                parent.x + view.centre[0],
                parent.y + view.centre[1] + view.radius + 3.0,
                4.0,
                true,
                "centre",
                Some(&style.colour),
            );
        }
    }

    // -- annotations

    fn annotation(&mut self, sheet: &Sheet, note: &Annotation, selected: bool) {
        let Some(view) = sheet.view(note.view) else {
            return;
        };
        let style = self.style("dimension");
        let colour = if note.sick || crate::follow::note_why(note).is_some() {
            SICK.to_owned()
        } else if selected {
            SELECTED.to_owned()
        } else {
            lower(&style.colour)
        };
        let pen = self.pen_of(&style, vec![], Some(&colour));
        self.set_pen(pen);
        self.brush = None;
        match note.kind.as_str() {
            CENTRE_MARK | CENTRELINE => self.centre_mark(view, note, &colour),
            NOTE | LEADER => self.note(view, note, &colour),
            k if symbols::is_symbol(k) => self.symbol(sheet, view, note, &colour),
            BALLOON => self.balloon(sheet, view, note, &colour),
            RADIUS | DIAMETER => self.radial(sheet, view, note, &colour),
            ANGULAR => self.angular(view, note, &colour),
            ORDINATE if !note.axis.is_empty() => self.ordinate(sheet, view, note, &colour),
            _ => self.linear(sheet, view, note, &colour),
        }
    }

    fn at(&self, view: &View, p: (f64, f64)) -> Pt {
        self.dev(view.x + p.0, view.y + p.1)
    }

    fn offset2(note: &Annotation) -> (f64, f64) {
        let mut o = note.offset.clone();
        o.extend([0.0, 0.0]);
        (o[0], o[1])
    }

    /// A distance, with witness lines back to the points it measures.
    fn linear(&mut self, sheet: &Sheet, view: &View, note: &Annotation, colour: &str) {
        if note.points.len() < 2 || note.points[0].len() < 2 || note.points[1].len() < 2 {
            return;
        }
        let style = self.style("dimension");
        let (p1, p2) = (
            (note.points[0][0], note.points[0][1]),
            (note.points[1][0], note.points[1][1]),
        );
        let (ox, oy) = Self::offset2(note);
        let (a, b);
        if note.kind == LINEAR {
            // read along one axis: the one it was told, else whichever the two points are
            // further apart on
            let horizontal = match note.axis.as_str() {
                "horizontal" => true,
                "vertical" => false,
                _ => (p2.0 - p1.0).abs() >= (p2.1 - p1.1).abs(),
            };
            if horizontal {
                a = (p1.0, p1.1 + oy);
                b = (p2.0, p1.1 + oy);
            } else {
                a = (p1.0 + ox, p1.1);
                b = (p1.0 + ox, p2.1);
            }
        } else {
            let (dx, dy) = (p2.0 - p1.0, p2.1 - p1.1);
            let length = dx.hypot(dy);
            let length = if length == 0.0 { 1.0 } else { length };
            let (nx, ny) = (-dy / length, dx / length);
            a = (p1.0 + nx * oy, p1.1 + ny * oy);
            b = (p2.0 + nx * oy, p2.1 + ny * oy);
        }
        let (da, db) = (self.at(view, a), self.at(view, b));
        self.line_dev(da, db);
        for (start, end) in [(p1, a), (p2, b)] {
            let (s, e) = (self.at(view, start), self.at(view, end));
            self.line_dev(s, e);
        }
        let size = style.arrow_size * 1.4;
        self.arrow_head(da, da.0 - db.0, da.1 - db.1, size);
        self.arrow_head(db, db.0 - da.0, db.1 - da.1, size);

        let scale = self.doc.view_scale(sheet, view);
        let mid = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
        // across a break it says how long the part is, not how long it is drawn
        let truth = crate::fx::with_true_length(view, note);
        self.caption(
            &truth,
            scale,
            view.x + mid.0,
            view.y + mid.1 + 1.2,
            style.text_height,
            true,
            colour,
        );
    }

    /// A dimension's words at a baseline point, middled on it or starting at it. A tolerance of
    /// two numbers goes after the value, one over the other and smaller, the upper limit on top.
    #[allow(clippy::too_many_arguments)]
    fn caption(
        &mut self,
        note: &Annotation,
        scale: f64,
        x: f64,
        y: f64,
        height: f64,
        middled: bool,
        colour: &str,
    ) {
        let parts = crate::standards::localise(self.doc, note.caption_parts(scale));
        if parts.stacked.is_empty() {
            let align = if middled { "centre" } else { "left" };
            self.text(&parts.main, x, y, height, false, align, Some(colour));
            return;
        }
        let small = if parts.full_size {
            height * 0.8
        } else {
            height * 0.6
        };
        let main_width = text_width(&parts.main, height, false);
        let gap = if parts.main.is_empty() {
            0.0
        } else {
            height * 0.3
        };
        let stack_width = parts
            .stacked
            .iter()
            .map(|t| text_width(t, small, false))
            .fold(0.0, f64::max);
        let start = if middled {
            x - (main_width + gap + stack_width) / 2.0
        } else {
            x
        };
        self.text(&parts.main, start, y, height, false, "left", Some(colour));
        let at = start + main_width + gap;
        // the pair is centred on the line of the value: limits at their full size sit a little
        // further apart than the smaller deviations
        let (up, down) = if parts.full_size {
            (y + height * 0.45, y - height * 0.55)
        } else {
            (y + height * 0.5, y - height * 0.1)
        };
        self.text(
            &parts.stacked[0],
            at,
            up,
            small,
            false,
            "left",
            Some(colour),
        );
        self.text(
            &parts.stacked[1],
            at,
            down,
            small,
            false,
            "left",
            Some(colour),
        );
    }

    fn radial(&mut self, sheet: &Sheet, view: &View, note: &Annotation, colour: &str) {
        if note.points.len() < 2 || note.points[1].len() < 2 {
            return;
        }
        let style = self.style("dimension");
        let rim = (note.points[1][0], note.points[1][1]);
        let (ox, oy) = Self::offset2(note);
        let tip = self.at(view, rim);
        let tail = self.at(view, (rim.0 + ox, rim.1 + oy));
        self.line_dev(tip, tail);
        self.arrow_head(tip, tip.0 - tail.0, tip.1 - tail.1, style.arrow_size * 1.4);
        let scale = self.doc.view_scale(sheet, view);
        self.caption(
            note,
            scale,
            view.x + rim.0 + ox,
            view.y + rim.1 + oy + 1.2,
            style.text_height,
            false,
            colour,
        );
    }

    /// A coordinate from a datum: a leader from the point out to a row (or column) beside the
    /// part, with the value written at its end. `axis` says which coordinate it is; the offset
    /// says how far from the datum the row lies.
    fn ordinate(&mut self, sheet: &Sheet, view: &View, note: &Annotation, colour: &str) {
        if note.points.len() < 2 || note.points.iter().take(2).any(|p| p.len() < 2) {
            return;
        }
        let style = self.style("dimension");
        let (origin, p) = (
            (note.points[0][0], note.points[0][1]),
            (note.points[1][0], note.points[1][1]),
        );
        let (ox, oy) = Self::offset2(note);
        let scale = self.doc.view_scale(sheet, view);
        let h = style.text_height;
        if note.axis == "horizontal" {
            let row = origin.1 + oy;
            let (a, b) = (self.at(view, p), self.at(view, (p.0, row)));
            self.line_dev(a, b);
            // written beyond the end of the leader, on the side it points to
            let below = row < p.1;
            self.caption(
                note,
                scale,
                view.x + p.0,
                view.y + row + if below { -h - 1.0 } else { 1.0 },
                h,
                true,
                colour,
            );
        } else {
            let column = origin.0 + ox;
            let (a, b) = (self.at(view, p), self.at(view, (column, p.1)));
            self.line_dev(a, b);
            let left = column < p.0;
            let words = note.caption(scale);
            let width = text_width(&words, h, false);
            let x = if left {
                column - 1.0 - width
            } else {
                column + 1.0
            };
            self.caption(
                note,
                scale,
                view.x + x,
                view.y + p.1 - h * 0.35,
                h,
                false,
                colour,
            );
        }
    }

    fn angular(&mut self, view: &View, note: &Annotation, colour: &str) {
        if note.points.len() < 3 || note.points.iter().take(3).any(|p| p.len() < 2) {
            return;
        }
        let style = self.style("dimension");
        let pt = |i: usize| (note.points[i][0], note.points[i][1]);
        let (a, vertex, b) = (pt(0), pt(1), pt(2));
        let mut o = note.offset.clone();
        let mut padded = Vec::new();
        padded.append(&mut o);
        padded.extend([0.0, 12.0]);
        let radius = padded[1].max(6.0);
        let start = (a.1 - vertex.1).atan2(a.0 - vertex.0);
        let end = (b.1 - vertex.1).atan2(b.0 - vertex.0);
        for point in [a, b] {
            let (v, p) = (self.at(view, vertex), self.at(view, point));
            self.line_dev(v, p);
        }
        let steps = 24;
        let mut sweep = end - start;
        while sweep > std::f64::consts::PI {
            sweep -= 2.0 * std::f64::consts::PI;
        }
        while sweep < -std::f64::consts::PI {
            sweep += 2.0 * std::f64::consts::PI;
        }
        let points: Vec<Pt> = (0..=steps)
            .map(|i| {
                let angle = start + sweep * f64::from(i) / f64::from(steps);
                self.at(
                    view,
                    (
                        vertex.0 + angle.cos() * radius,
                        vertex.1 + angle.sin() * radius,
                    ),
                )
            })
            .collect();
        self.path_dev(&points);
        let mid = start + sweep / 2.0;
        self.text(
            &note.caption(1.0),
            view.x + vertex.0 + mid.cos() * (radius + 3.0),
            view.y + vertex.1 + mid.sin() * (radius + 3.0),
            style.text_height,
            false,
            "centre",
            Some(colour),
        );
    }

    fn centre_mark(&mut self, view: &View, note: &Annotation, colour: &str) {
        if note.points.is_empty() || note.points[0].len() < 2 {
            return;
        }
        let style = self.style("centre");
        let pen = self.pen_of(&style, vec![8.0, 2.0, 1.5, 2.0], Some(colour));
        self.set_pen(pen);
        if note.shape == "line" && note.points.len() >= 2 && note.points[1].len() >= 2 {
            // a centre line: one line from its first end to its second
            let (a, b) = (
                self.at(view, (note.points[0][0], note.points[0][1])),
                self.at(view, (note.points[1][0], note.points[1][1])),
            );
            self.line_dev(a, b);
            return;
        }
        let c = (note.points[0][0], note.points[0][1]);
        let reach = if note.value == 0.0 { 6.0 } else { note.value }.max(3.0);
        for (dx, dy) in [(reach, 0.0), (0.0, reach)] {
            let (a, b) = (
                self.at(view, (c.0 - dx, c.1 - dy)),
                self.at(view, (c.0 + dx, c.1 + dy)),
            );
            self.line_dev(a, b);
        }
    }

    // -- symbols

    /// A line between two points of the sheet (Y up).
    fn sheet_line(&mut self, a: Pt, b: Pt) {
        let (da, db) = (self.dev(a.0, a.1), self.dev(b.0, b.1));
        self.line_dev(da, db);
    }

    /// The things a symbol is made of, put on the sheet about `origin`.
    fn put_prims(&mut self, prims: &[Prim], origin: Pt, colour: &str) {
        for p in prims {
            let at = |q: (f64, f64)| self.dev(origin.0 + q.0, origin.1 + q.1);
            match p {
                Prim::Line(a, b) => {
                    let (da, db) = (at(*a), at(*b));
                    self.line_dev(da, db);
                }
                Prim::Path(v) => {
                    let pts: Vec<Pt> = v.iter().map(|q| at(*q)).collect();
                    self.brush = None;
                    self.path_dev(&pts);
                }
                Prim::Poly(v, fill) => {
                    let pts: Vec<Pt> = v.iter().map(|q| at(*q)).collect();
                    self.brush = fill.then(|| self.pen.colour.clone());
                    self.polygon_dev(&pts);
                    self.brush = None;
                }
                Prim::Circle(c, r) => {
                    let d = at(*c);
                    self.brush = None;
                    self.ellipse_dev(d, *r);
                }
                Prim::Text {
                    text,
                    at: q,
                    height,
                    align,
                    bold,
                } => {
                    self.text(
                        text,
                        origin.0 + q.0,
                        origin.1 + q.1,
                        *height,
                        *bold,
                        align,
                        Some(colour),
                    );
                }
            }
        }
    }

    /// Where a frame attached to a dimension or a leader goes: the middle of its left edge, and
    /// whether it is middled on the point (a dimension) or starts at it (a leader).
    fn attached_seat(
        &self,
        sheet: &Sheet,
        view: &View,
        note: &Annotation,
        h: f64,
    ) -> Option<(Pt, bool)> {
        let id = symbols::settings(note).get("attach")?.as_i64()?;
        let target = sheet.annotations.iter().find(|a| a.id == id)?;
        let side = 2.0 * h;
        if target.points.is_empty() || target.points[0].len() < 2 {
            return None;
        }
        let p0 = (target.points[0][0], target.points[0][1]);
        let (ox, oy) = Self::offset2(target);
        match target.kind.as_str() {
            LEADER | NOTE => {
                let (x, y) = (view.x + p0.0 + ox, view.y + p0.1 + oy);
                Some(((x, y - 0.6 * h - side / 2.0), false))
            }
            _ if target.points.len() >= 2 && target.points[1].len() >= 2 => {
                let p1 = (target.points[1][0], target.points[1][1]);
                let mid = if target.kind == LINEAR {
                    let horizontal = match target.axis.as_str() {
                        "horizontal" => true,
                        "vertical" => false,
                        _ => (p1.0 - p0.0).abs() >= (p1.1 - p0.1).abs(),
                    };
                    if horizontal {
                        ((p0.0 + p1.0) / 2.0, p0.1 + oy)
                    } else {
                        (p0.0 + ox, (p0.1 + p1.1) / 2.0)
                    }
                } else {
                    ((p0.0 + p1.0) / 2.0 + ox, (p0.1 + p1.1) / 2.0 + oy)
                };
                Some((
                    (view.x + mid.0, view.y + mid.1 - 1.0 - side / 2.0 - 0.5 * h),
                    true,
                ))
            }
            _ => None,
        }
    }

    /// A leader from the place a symbol marks to the symbol, with its arrow head on the place.
    fn leader_line(&mut self, from: Pt, to: Pt, arrow: f64) {
        if (to.0 - from.0).hypot(to.1 - from.1) <= 1e-6 {
            return;
        }
        self.sheet_line(from, to);
        let (a, b) = (self.dev(from.0, from.1), self.dev(to.0, to.1));
        self.arrow_head(a, a.0 - b.0, a.1 - b.1, arrow);
    }

    /// A surface texture, weld, edge, datum or tolerance symbol: the symbol itself, and the
    /// leader from the place it marks when it stands away from it.
    fn symbol(&mut self, sheet: &Sheet, view: &View, note: &Annotation, colour: &str) {
        if note.points.is_empty() || note.points[0].len() < 2 {
            return;
        }
        let h = self.style("text").text_height;
        let arrow = self.style("text").arrow_size * 1.4;
        let tip = (view.x + note.points[0][0], view.y + note.points[0][1]);
        let (ox, oy) = Self::offset2(note);
        let seat = (tip.0 + ox, tip.1 + oy);
        let away = ox.hypot(oy) > 1e-6;
        // (the symbol's own items start here, after any leader: where it is drawn is kept)
        let mut from = self.items.len();
        let mut stand = (ox, oy);
        let mut fixed = false;
        // (a datum symbol or target is drawn whole from the place it marks, its line and its
        // triangle or cross with it, but only its box or circle moves when it is carried: the
        // mark is that body, not the whole symbol; run 6, the outline was twice its height)
        let mut body: Option<[f64; 4]> = None;
        match note.kind.as_str() {
            symbols::REF_FEATURE | symbols::TARGET => {
                let reach = if away { ox.hypot(oy) } else { 4.0 * h };
                let dir = if away {
                    (ox / reach, oy / reach)
                } else {
                    (0.0, 1.0)
                };
                stand = (dir.0 * reach, dir.1 * reach);
                let prims = symbols::prims_of(note, h, dir, reach);
                self.put_prims(&prims, tip, colour);
                let half = if note.kind == symbols::REF_FEATURE {
                    symbols::DatumFeature::side(h) / 2.0
                } else {
                    symbols::DatumTarget::radius(h)
                };
                let c = (tip.0 + stand.0, tip.1 + stand.1);
                body = Some([c.0 - half, c.1 - half, c.0 + half, c.1 + half]);
            }
            symbols::GDT => {
                let frame = symbols::GdtFrame::from_json(&symbols::settings(note));
                if let Some((origin, middled)) = self.attached_seat(sheet, view, note, h) {
                    let shift = if middled { -frame.width(h) / 2.0 } else { 0.0 };
                    let prims = symbols::prims_of(note, h, (1.0, 0.0), 0.0);
                    self.put_prims(&prims, (origin.0 + shift, origin.1), colour);
                    fixed = true;
                } else {
                    let left = if ox < 0.0 { -frame.width(h) } else { 0.0 };
                    if away {
                        let end = (seat.0, seat.1);
                        self.leader_line(tip, end, arrow);
                        from = self.items.len();
                    }
                    let prims = symbols::prims_of(note, h, (1.0, 0.0), 0.0);
                    self.put_prims(&prims, (seat.0 + left, seat.1), colour);
                }
            }
            symbols::WELD => {
                if away {
                    self.leader_line(tip, seat, arrow);
                    from = self.items.len();
                }
                let dir = if ox < 0.0 { (-1.0, 0.0) } else { (1.0, 0.0) };
                let prims = symbols::prims_of(note, h, dir, 0.0);
                self.put_prims(&prims, seat, colour);
            }
            _ => {
                if away {
                    self.leader_line(tip, seat, arrow);
                    from = self.items.len();
                }
                let prims = symbols::prims_of(note, h, (1.0, 0.0), 0.0);
                self.put_prims(&prims, seat, colour);
            }
        }
        let bounds = body.or_else(|| {
            self.items[from..]
                .iter()
                .filter_map(Item::bounds)
                .reduce(|a, b| {
                    [
                        a[0].min(b[0]),
                        a[1].min(b[1]),
                        a[2].max(b[2]),
                        a[3].max(b[3]),
                    ]
                })
        });
        if let Some(bounds) = bounds {
            let free = note.kind == symbols::SURFACE
                && symbols::SurfaceTexture::from_json(&symbols::settings(note)).others;
            self.marks.push(crate::scene::Mark {
                id: note.id,
                kind: note.kind.clone(),
                bounds,
                offset: [stand.0, stand.1],
                at: [note.points[0][0], note.points[0][1]],
                free,
                fixed,
            });
        }
    }

    fn note(&mut self, view: &View, note: &Annotation, colour: &str) {
        let style = self.style("text");
        // formatted words and multi-piece leaders are laid out by `richnote`
        if crate::richnote::handles(note) {
            let items = crate::richnote::items(
                note,
                (view.x, view.y),
                style.text_height,
                style.arrow_size,
                &self.pen,
                &lower(colour),
            );
            self.items.extend(items);
            return;
        }
        if note.points.is_empty() || note.points[0].len() < 2 {
            return;
        }
        let anchor = (note.points[0][0], note.points[0][1]);
        let (ox, oy) = Self::offset2(note);
        if note.kind == LEADER {
            let (a, b) = (
                self.at(view, anchor),
                self.at(view, (anchor.0 + ox, anchor.1 + oy)),
            );
            self.line_dev(a, b);
            self.arrow_head(a, a.0 - b.0, a.1 - b.1, style.arrow_size * 1.4);
        }
        self.text(
            &note.text,
            view.x + anchor.0 + ox,
            view.y + anchor.1 + oy + 1.2,
            style.text_height,
            false,
            "left",
            Some(colour),
        );
    }

    /// An item number in a bubble, on a leader pointing at the part. The number comes from the
    /// sheet's parts list rather than from the balloon, so the two cannot drift apart.
    fn balloon(&mut self, sheet: &Sheet, view: &View, note: &Annotation, colour: &str) {
        if note.points.is_empty() || note.points[0].len() < 2 {
            return;
        }
        let style = self.style("text");
        let tip = (note.points[0][0], note.points[0][1]);
        let (ox, oy) = Self::offset2(note);
        let seat = (tip.0 + ox, tip.1 + oy);
        let number = if !note.text.is_empty() {
            note.text.clone()
        } else {
            match self.doc.balloon_number(sheet, note) {
                0 => "?".to_owned(),
                n => n.to_string(),
            }
        };
        // wide enough for the number it actually holds
        let radius = (2.0 + 1.5 * number.chars().count() as f64).max(3.6);

        let (a, b) = (self.at(view, tip), self.at(view, seat));
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let length = dx.hypot(dy);
        let dim = self.style("dimension");
        let pen = self.pen_of(&dim, vec![], Some(colour));
        self.set_pen(pen);
        self.brush = None;
        if length > 1e-6 {
            // stop the leader at the bubble rather than running under it
            let stop = radius;
            if length > stop {
                self.line_dev(a, (b.0 - dx / length * stop, b.1 - dy / length * stop));
            }
            self.arrow_head(a, -dx, -dy, style.arrow_size * 1.2);
        }
        let centre = self.at(view, seat);
        self.brush = Some(PAPER.to_owned());
        match note.shape.as_str() {
            "hex" => {
                let points: Vec<Pt> = (0..6)
                    .map(|i| {
                        let t = f64::from(30 + 60 * i).to_radians();
                        (centre.0 + radius * t.cos(), centre.1 + radius * t.sin())
                    })
                    .collect();
                self.polygon_dev(&points);
            }
            "square" => self.rect_dev(
                (centre.0 - radius, centre.1 - radius),
                (centre.0 + radius, centre.1 + radius),
            ),
            _ => self.ellipse_dev(centre, radius),
        }
        self.brush = None;
        // sat on the bubble's middle, not its baseline, so the digits look centred in it
        self.text(
            &number,
            view.x + seat.0,
            view.y + seat.1 - style.text_height * 0.36,
            style.text_height,
            true,
            "centre",
            Some(colour),
        );
    }

    // -- the parts list

    /// The table of what the assembly is made of: the heading on top and the rows below it in
    /// order, the table growing up from its bottom edge, the way a parts list sits above a title
    /// block: adding a part pushes the table up into empty paper instead of down through the block.
    fn parts_list(&mut self, table: &PartsList, selected: bool) {
        let style = self.style("border");
        let text_style = self.style("text");
        let colour = lower(if selected { SELECTED } else { &style.colour });
        let (x0, y0) = table.origin();
        let lines = table.rows.len() + usize::from(table.heading);
        if lines == 0 {
            return;
        }
        let width = table.width();
        let height = lines as f64 * table.row_height;

        let pen = self.pen_of(&style, vec![], Some(&colour));
        self.set_pen(pen);
        self.brush = None;
        let (a, b) = (self.dev(x0, y0 + height), self.dev(x0 + width, y0));
        self.rect_dev(a, b);

        let thin = self.style("dimension");
        let pen = self.pen_of(&thin, vec![], Some(&colour));
        self.set_pen(pen);
        for i in 1..lines {
            let y = y0 + i as f64 * table.row_height;
            let (p, q) = (self.dev(x0, y), self.dev(x0 + width, y));
            self.line_dev(p, q);
        }
        let mut x = x0;
        for column in &table.columns[..table.columns.len().saturating_sub(1)] {
            x += table.column_width(column);
            let (p, q) = (self.dev(x, y0), self.dev(x, y0 + height));
            self.line_dev(p, q);
        }
        // the heading at the top, then the rows in order downwards
        let n = table.rows.len();
        for (index, row) in table.rows.iter().enumerate() {
            let y = y0 + (n - 1 - index) as f64 * table.row_height;
            self.row_text(
                table,
                Some(row),
                x0,
                y,
                table.text_height,
                &text_style.colour,
                false,
            );
        }
        if table.heading {
            let y = y0 + n as f64 * table.row_height;
            self.row_text(
                table,
                None,
                x0,
                y,
                table.text_height,
                &text_style.colour,
                true,
            );
        }
        let error = self.state.lists.get(&table.id).cloned().unwrap_or_default();
        if !error.is_empty() && table.rows.is_empty() {
            self.text(
                &error,
                x0 + 1.6,
                y0 + height / 2.0,
                table.text_height,
                false,
                "left",
                Some(SICK),
            );
        }
    }

    /// A table of words: a frame, a line under every row and between the columns, a title row
    /// across the top and the column names under it, the rows below in order.
    fn table(&mut self, table: &Table, selected: bool) {
        let lines = table.lines();
        if lines == 0 || table.columns.is_empty() {
            return;
        }
        let style = self.style("border");
        let text_style = self.style("text");
        let colour = lower(if selected {
            SELECTED
        } else if crate::follow::table_why(table).is_some() {
            SICK
        } else {
            &style.colour
        });
        let (x0, y0) = table.origin_point();
        let (width, height) = (table.width(), table.height());
        let pen = self.pen_of(&style, vec![], Some(&colour));
        self.set_pen(pen);
        self.brush = None;
        let (a, b) = (self.dev(x0, y0 + height), self.dev(x0 + width, y0));
        self.rect_dev(a, b);
        let thin = self.style("dimension");
        let pen = self.pen_of(&thin, vec![], Some(&colour));
        self.set_pen(pen);
        for i in 1..lines {
            let y = y0 + i as f64 * table.row_height;
            let (p, q) = (self.dev(x0, y), self.dev(x0 + width, y));
            self.line_dev(p, q);
        }
        // the title row has no column lines through it
        let columns_top = if table.title.is_empty() {
            y0 + height
        } else {
            y0 + height - table.row_height
        };
        let mut x = x0;
        for c in 0..table.columns.len().saturating_sub(1) {
            x += table.column_width(c);
            let (p, q) = (self.dev(x, y0), self.dev(x, columns_top));
            self.line_dev(p, q);
        }
        let th = table.text_height;
        let baseline = |row_bottom: f64| row_bottom + (table.row_height - th) / 2.0 + th * 0.15;
        let ink = lower(&text_style.colour);
        if !table.title.is_empty() {
            self.text(
                &table.title,
                x0 + width / 2.0,
                baseline(y0 + height - table.row_height),
                th * 1.15,
                true,
                "centre",
                Some(&ink),
            );
        }
        let mut row_top = columns_top;
        let mut write = |p: &mut Self, cells: &[String], bold: bool| {
            row_top -= table.row_height;
            let mut x = x0;
            for (c, _) in table.columns.iter().enumerate() {
                let span = table.column_width(c);
                let cell = cells.get(c).map_or("", String::as_str);
                // the numbers of a hole table sit in the middle of their box, words at its left
                if table.kind == "hole" && c > 0 {
                    p.text(
                        cell,
                        x + span / 2.0,
                        baseline(row_top),
                        th,
                        bold,
                        "centre",
                        Some(&ink),
                    );
                } else {
                    p.text(
                        &elide(cell, span - 3.0, th),
                        x + 1.6,
                        baseline(row_top),
                        th,
                        bold,
                        "left",
                        Some(&ink),
                    );
                }
                x += span;
            }
        };
        if table.heading {
            write(self, &table.columns, true);
        }
        for row in &table.rows {
            write(self, row, false);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn row_text(
        &mut self,
        table: &PartsList,
        row: Option<&Row>,
        x0: f64,
        y: f64,
        height: f64,
        colour: &str,
        bold: bool,
    ) {
        let mut x = x0;
        let baseline = y + (table.row_height - height) / 2.0 + height * 0.15;
        for column in &table.columns {
            let span = table.column_width(column);
            let text = match row {
                None => column_name(column),
                Some(r) => row_value(r, column),
            };
            // numbers in the middle of their box, words against the left of it
            if column == "item" || column == "qty" {
                self.text(
                    &text,
                    x + span / 2.0,
                    baseline,
                    height,
                    bold,
                    "centre",
                    Some(colour),
                );
            } else {
                self.text(
                    &elide(&text, span - 3.0, height),
                    x + 1.6,
                    baseline,
                    height,
                    bold,
                    "left",
                    Some(colour),
                );
            }
            x += span;
        }
    }
}

/// Paint one sheet, whole. `model` is what the sheet's first base view's model tells a title
/// block ({Model.*}); `ctx` what the drawing's file and the day tell it.
pub fn paint(
    doc: &Drawing,
    sheet: &Sheet,
    state: &State,
    ctx: &Context,
    model: &IndexMap<String, String>,
    opts: &PaintOptions,
) -> Scene {
    paint_marked(doc, sheet, state, ctx, model, opts).0
}

/// [`paint`], and where each symbol was drawn (for a window to move them with the mouse).
pub fn paint_marked(
    doc: &Drawing,
    sheet: &Sheet,
    state: &State,
    ctx: &Context,
    model: &IndexMap<String, String>,
    opts: &PaintOptions,
) -> (Scene, Vec<crate::scene::Mark>) {
    let (width, height) = sheet.extent();
    let mut p = Painter {
        doc,
        state,
        h: height,
        items: Vec::new(),
        pen: Pen {
            width: 1.0,
            colour: "#000000".into(),
            dash: vec![],
        },
        brush: None,
        marks: Vec::new(),
    };
    if opts.with_paper {
        p.paper(width, height);
    }
    p.border(sheet, width, height);
    let values = properties_for(doc, sheet, ctx, model);
    p.title_block(sheet, width, height, &values);
    for view in &sheet.views {
        p.view(
            sheet,
            view,
            opts.selection.contains(&view.id),
            opts.on_screen,
        );
    }
    for note in &sheet.annotations {
        // (the fields of a formatted note are filled in from the title block's values)
        let note = crate::richnote::with_fields(note, &values);
        p.annotation(sheet, &note, opts.selection.contains(&note.id));
    }
    for table in &sheet.parts_lists {
        p.parts_list(table, opts.selection.contains(&table.id));
    }
    for table in &sheet.tables {
        p.table(table, opts.selection.contains(&table.id));
    }
    (
        Scene {
            width,
            height,
            items: p.items,
        },
        p.marks,
    )
}

/// The things drawn for one note, each with the layer a drawing file keeps it on: what a file that
/// cannot take a scene whole (DXF) is made from.
pub(crate) fn note_items(
    doc: &Drawing,
    sheet: &Sheet,
    state: &State,
    note: &Annotation,
) -> Vec<(&'static str, Item)> {
    let layer = match note.kind.as_str() {
        CENTRE_MARK | CENTRELINE => "CENTRE",
        _ => "ANNOTATION",
    };
    let values = properties_for(doc, sheet, &Context::default(), &IndexMap::new());
    let note = crate::richnote::with_fields(note, &values);
    // (this is what the DXF is made from: italic words stay words there)
    crate::richnote::upright_italics(|| {
        painted(doc, sheet, state, layer, |p| {
            p.annotation(sheet, &note, false)
        })
    })
}

/// The things drawn for one table of words, on the layer of tables.
pub(crate) fn table_items(
    doc: &Drawing,
    sheet: &Sheet,
    state: &State,
    table: &Table,
) -> Vec<(&'static str, Item)> {
    painted(doc, sheet, state, "TABLE", |p| p.table(table, false))
}

fn painted(
    doc: &Drawing,
    sheet: &Sheet,
    state: &State,
    layer: &'static str,
    draw: impl FnOnce(&mut Painter),
) -> Vec<(&'static str, Item)> {
    let (_, height) = sheet.extent();
    let mut p = Painter {
        doc,
        state,
        h: height,
        items: Vec::new(),
        pen: Pen {
            width: 1.0,
            colour: "#000000".into(),
            dash: vec![],
        },
        brush: None,
        marks: Vec::new(),
    };
    draw(&mut p);
    p.items.into_iter().map(|i| (layer, i)).collect()
}
