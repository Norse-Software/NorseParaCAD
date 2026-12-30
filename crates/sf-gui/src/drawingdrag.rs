//! Moving a symbol of a drawing with the mouse: a tolerance frame, a datum feature or target, a
//! surface texture, weld or edge symbol is picked up where the left button goes down on it and
//! put where it is let go (`drawing.set_symbol`), kept inside the sheet. A symbol that marks a
//! place stays tied to it by its leader (moving it changes where it stands from the place); the
//! "all other surfaces" symbol stands free and moves itself. A tolerance frame that sits on a
//! dimension moves with the dimension, not by itself.

use eframe::egui::{self, Color32, Pos2, Rect, Stroke};
use serde_json::json;
use sf_bridge::Mark;

use crate::shell::Shell;
use crate::sketchedit::V2;

/// A symbol being carried: the mark as it was drawn, where the pointer went down and is now.
#[derive(Debug, Clone, PartialEq)]
pub struct SymbolDrag {
    pub mark: Mark,
    pub start: V2,
    pub now: V2,
    /// The sheet's size, to keep the symbol on it.
    pub sheet: [f64; 2],
}

/// The kind of a tolerance frame's annotation.
const FRAME: &str = "gdt_frame";

fn drag_id() -> egui::Id {
    egui::Id::new("sheet-symbol-drag")
}

/// The symbol being carried on a sheet, if one is.
pub fn carried(ctx: &egui::Context) -> Option<SymbolDrag> {
    ctx.data(|d| d.get_temp::<SymbolDrag>(drag_id()))
}

/// How far a box may move by `delta` and stay on a sheet `w` x `h` (millimetres): the move is
/// cut short at the sheet's edges. A box wider (or taller) than the sheet keeps its left (bottom)
/// edge on the sheet.
pub fn keep_inside(bounds: [f64; 4], delta: V2, w: f64, h: f64) -> V2 {
    let along = |lo: f64, hi: f64, d: f64, size: f64| {
        let d = d.min(size - hi);
        d.max(-lo)
    };
    [
        along(bounds[0], bounds[2], delta[0], w),
        along(bounds[1], bounds[3], delta[1], h),
    ]
}

/// The x of a tolerance frame's stand-off after its box is moved by `dx`: a frame with a
/// stand-off below zero is drawn left of where its leader ends, so the stand-off is worked out
/// from where the box is to be. `width` is the frame's width.
pub fn frame_offset(old: f64, dx: f64, width: f64) -> f64 {
    let left = if old < 0.0 { old - width } else { old } + dx;
    if left >= 0.0 {
        left
    } else if left + width < 0.0 {
        left + width
    } else if left > -width / 2.0 {
        // the box over the leader's end: the nearer of the two ways it can stand
        0.0
    } else {
        -1e-3
    }
}

/// The topmost mark whose box holds `p` (the box grown by `slack` millimetres).
pub fn mark_at(marks: &[Mark], p: V2, slack: f64) -> Option<&Mark> {
    marks.iter().rev().find(|m| {
        let b = m.bounds;
        p[0] >= b[0] - slack && p[0] <= b[2] + slack && p[1] >= b[1] - slack && p[1] <= b[3] + slack
    })
}

fn round2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

/// What `drawing.set_symbol` is given for a mark moved by `delta` (already kept inside).
pub fn moved_args(m: &Mark, delta: V2) -> serde_json::Value {
    if m.free {
        return json!({"annotation": m.id,
                      "at": [round2(m.at[0] + delta[0]), round2(m.at[1] + delta[1])]});
    }
    let x = if m.kind == FRAME {
        frame_offset(m.offset[0], delta[0], m.bounds[2] - m.bounds[0])
    } else {
        m.offset[0] + delta[0]
    };
    json!({"annotation": m.id, "offset": [round2(x), round2(m.offset[1] + delta[1])]})
}

impl Shell {
    /// Pick a symbol up (the left button went down on it with no tool on) and carry it; on
    /// release it is put where the pointer took it, inside the sheet. Gives true while a symbol
    /// is carried, so the sheet is not panned by the drag.
    pub fn symbol_drag(
        &mut self,
        ui: &egui::Ui,
        resp: &egui::Response,
        info: &sf_bridge::DrawingInfo,
        to_world: &dyn Fn(Pos2) -> V2,
    ) -> bool {
        let ctx = ui.ctx().clone();
        if resp.drag_started_by(egui::PointerButton::Primary)
            && self.sheet_tool.is_none()
            && self.markup.moving.is_none()
        {
            let press = ui
                .input(|i| i.pointer.press_origin())
                .or_else(|| resp.interact_pointer_pos());
            let slack = self.sheet_reach(self.active).min(2.0);
            if let Some(p) = press
                && let Some(m) = mark_at(&info.marks, to_world(p), slack)
            {
                if m.fixed {
                    self.status = "This tolerance frame sits on its dimension: move the \
                                   dimension and the frame goes with it"
                        .into();
                } else {
                    let w = to_world(p);
                    let d = SymbolDrag {
                        mark: m.clone(),
                        start: w,
                        now: w,
                        sheet: [info.width, info.height],
                    };
                    ctx.data_mut(|x| x.insert_temp(drag_id(), d));
                }
            }
        }
        let Some(mut d) = carried(&ctx) else {
            return false;
        };
        if let Some(p) = ui.input(|i| i.pointer.latest_pos()) {
            d.now = to_world(p);
        }
        if resp.drag_stopped() || (!resp.dragged() && !resp.drag_started()) {
            ctx.data_mut(|x| x.remove::<SymbolDrag>(drag_id()));
            let delta = keep_inside(
                d.mark.bounds,
                [d.now[0] - d.start[0], d.now[1] - d.start[1]],
                d.sheet[0],
                d.sheet[1],
            );
            if delta[0].hypot(delta[1]) > 1e-6 {
                self.drawing_command("drawing.set_symbol", moved_args(&d.mark, delta));
            }
        } else {
            ctx.data_mut(|x| x.insert_temp(drag_id(), d));
        }
        true
    }

    /// The outline of the symbol being carried, where it would land.
    pub fn symbol_drag_paint(
        &self,
        painter: &egui::Painter,
        at: &dyn Fn(V2) -> Pos2,
        accent: Color32,
    ) {
        let Some(d) = carried(painter.ctx()) else {
            return;
        };
        let b = d.mark.bounds;
        let delta = keep_inside(
            b,
            [d.now[0] - d.start[0], d.now[1] - d.start[1]],
            d.sheet[0],
            d.sheet[1],
        );
        let r = Rect::from_two_pos(
            at([b[0] + delta[0], b[1] + delta[1]]),
            at([b[2] + delta[0], b[3] + delta[1]]),
        )
        .expand(2.0);
        painter.rect_filled(r, 0.0, accent.gamma_multiply(0.15));
        painter.rect_stroke(r, 0.0, Stroke::new(1.5, accent), egui::StrokeKind::Middle);
    }
}

#[cfg(test)]
mod tests {
    use super::{frame_offset, keep_inside, mark_at, moved_args};
    use serde_json::json;
    use sf_bridge::Mark;

    #[test]
    fn a_box_moved_past_an_edge_of_the_sheet_stops_at_it() {
        let b = [10.0, 20.0, 30.0, 25.0];
        assert_eq!(keep_inside(b, [5.0, 5.0], 297.0, 210.0), [5.0, 5.0]);
        assert_eq!(keep_inside(b, [-50.0, 0.0], 297.0, 210.0), [-10.0, 0.0]);
        assert_eq!(keep_inside(b, [300.0, 300.0], 297.0, 210.0), [267.0, 185.0]);
        assert_eq!(keep_inside(b, [0.0, -40.0], 297.0, 210.0), [0.0, -20.0]);
    }

    #[test]
    fn a_frame_stands_off_to_the_side_its_box_is_moved_to() {
        // right of the leader's end, moved further right
        assert_eq!(frame_offset(10.0, 5.0, 30.0), 15.0);
        // moved well left: drawn right-aligned at the leader's end, the box where it was asked
        let x = frame_offset(10.0, -60.0, 30.0);
        assert!((x - (-20.0)).abs() < 1e-12, "{x}");
        // and back again
        assert!((frame_offset(-20.0, 60.0, 30.0) - 10.0).abs() < 1e-12);
        // over the leader's end: one of the two places next to it
        assert_eq!(frame_offset(10.0, -15.0, 30.0), 0.0);
        assert!(frame_offset(10.0, -30.0, 30.0) < 0.0);
    }

    #[test]
    fn the_topmost_symbol_under_the_pointer_is_picked_and_moved_by_its_offset_or_its_place() {
        let m = |id, b: [f64; 4], free| Mark {
            id,
            kind: "surface_texture".into(),
            bounds: b,
            offset: [0.0, 0.0],
            at: [1.0, 2.0],
            free,
            fixed: false,
        };
        let marks = [
            m(1, [0.0, 0.0, 10.0, 10.0], false),
            m(2, [5.0, 5.0, 15.0, 15.0], true),
        ];
        assert_eq!(mark_at(&marks, [7.0, 7.0], 0.0).map(|m| m.id), Some(2));
        assert_eq!(mark_at(&marks, [1.0, 1.0], 0.0).map(|m| m.id), Some(1));
        assert!(mark_at(&marks, [20.0, 1.0], 0.0).is_none());
        assert_eq!(mark_at(&marks, [16.0, 7.0], 1.5).map(|m| m.id), Some(2));
        assert_eq!(
            moved_args(&marks[0], [3.0, -4.0]),
            json!({"annotation": 1, "offset": [3.0, -4.0]})
        );
        assert_eq!(
            moved_args(&marks[1], [3.0, -4.0]),
            json!({"annotation": 2, "at": [4.0, -2.0]})
        );
    }
}
