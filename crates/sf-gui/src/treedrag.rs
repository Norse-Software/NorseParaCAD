//! Dragging a feature up or down the model tree to build it in another place. The drop is
//! `feature.move` with `strict`: a move that would put a feature above what it is built from,
//! below what is built from it, or stop a later feature from building (or lose what it is built
//! on) is refused by the session and the order stays as it was. The refusal is a keyed problem
//! on the feature (Problems view, card), and goes when a later move is made.

use eframe::egui::{self, Align2, FontId, Pos2, Rect, Stroke, WidgetInfo, WidgetType};
use serde_json::Value;

use crate::messages::{ProblemKey, Report, Severity, Subject, problem_doc};
use crate::shell::Shell;

/// The catalogue code of a refused reorder.
pub const REORDER_REFUSED: &str = "feature.reorder_refused";

/// A feature being dragged in the tree: the document, the feature and its place in the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TreeDrag {
    pub doc: usize,
    pub feature: i64,
    pub from: usize,
}

/// The place in the list (0 to the number of features) a drop on the row of feature `fi` means:
/// before it when the pointer is in the row's upper half, after it otherwise.
pub fn drop_slot(fi: usize, upper: bool) -> usize {
    if upper { fi } else { fi + 1 }
}

/// The index `feature.move` is given for the feature at `from` dropped at `slot`, or `None` when
/// it would stay where it is.
pub fn drop_index(from: usize, slot: usize) -> Option<usize> {
    let to = if slot > from { slot - 1 } else { slot };
    (to != from).then_some(to)
}

/// The row under the pointer and the slot a drop there means: rows are `(feature index, rect)`.
/// Above the first row is slot 0 and below the last row is after it.
pub fn slot_at(rows: &[(usize, Rect)], y: f32) -> Option<(usize, usize, Rect)> {
    let first = rows.first()?;
    let last = rows.last()?;
    if y < first.1.top() {
        return Some((first.0, drop_slot(first.0, true), first.1));
    }
    if y > last.1.bottom() {
        return Some((last.0, drop_slot(last.0, false), last.1));
    }
    rows.iter()
        .find(|(_, r)| y >= r.top() && y <= r.bottom())
        .map(|(fi, r)| (*fi, drop_slot(*fi, y < r.center().y), *r))
}

fn drag_id() -> egui::Id {
    egui::Id::new("tree-feature-drag")
}

/// The feature being dragged in the tree, if one is.
pub fn dragging(ctx: &egui::Context) -> Option<TreeDrag> {
    ctx.data(|d| d.get_temp::<TreeDrag>(drag_id()))
}

impl Shell {
    /// After the tree's rows are drawn: start a drag on the row it began on, show where the
    /// feature would go while it is carried, and on release ask the session to move it there.
    /// `rows` are the feature rows drawn, with their place in the list; `started` the feature a
    /// drag began on this frame. Gives the move to make (feature id, index), if the drop asks
    /// for one.
    pub fn tree_drag(
        &mut self,
        ui: &egui::Ui,
        doc: usize,
        rows: &[(usize, Rect)],
        started: Option<(i64, usize)>,
    ) -> Option<(i64, usize)> {
        let ctx = ui.ctx().clone();
        if let Some((feature, from)) = started {
            ctx.data_mut(|d| {
                d.insert_temp(drag_id(), TreeDrag { doc, feature, from });
            });
            self.reorder_resolve(doc);
        }
        let drag = dragging(&ctx).filter(|d| d.doc == doc)?;
        let pointer = ctx.input(|i| i.pointer.latest_pos());
        let target = pointer.and_then(|p| slot_at(rows, p.y));
        let released = ctx.input(|i| !i.pointer.primary_down());
        let name = self
            .docs
            .get(doc)
            .and_then(|d| d.features.iter().find(|f| f.id == drag.feature))
            .map(|f| f.name.clone())
            .unwrap_or_default();
        if released {
            ctx.data_mut(|d| d.remove::<TreeDrag>(drag_id()));
            let (_, slot, _) = target?;
            let to = drop_index(drag.from, slot)?;
            self.status = format!("Moving {name}...");
            return Some((drag.feature, to));
        }
        // where it would land: a line between the rows, and the name by the pointer
        if let (Some((_, slot, r)), Some(p)) = (target, pointer) {
            let t = crate::theme::tokens_of(ui);
            let y = if rows.iter().any(|(fi, _)| *fi == slot) {
                rows.iter()
                    .find(|(fi, _)| *fi == slot)
                    .map_or(r.top(), |(_, q)| q.top())
            } else {
                r.bottom()
            };
            let x = ui.clip_rect().x_range();
            let painter = ui.ctx().layer_painter(egui::LayerId::new(
                egui::Order::Tooltip,
                egui::Id::new("tree-drag-line"),
            ));
            let line = Rect::from_x_y_ranges(x, (y - 1.0)..=(y + 1.0));
            painter.line_segment(
                [Pos2::new(line.left(), y), Pos2::new(line.right(), y)],
                Stroke::new(2.0, t.accent),
            );
            painter.text(
                p + egui::vec2(14.0, 0.0),
                Align2::LEFT_CENTER,
                &name,
                FontId::proportional(13.0),
                t.text,
            );
            // (said to a screen reader, and to the tests, which cannot see the line)
            let said = match drop_index(drag.from, slot) {
                Some(to) => format!("Drop {name} at place {}", to + 1),
                None => format!("Drop {name} where it is"),
            };
            let r = ui.interact(line, egui::Id::new("tree-drag-mark"), egui::Sense::hover());
            r.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, said.clone()));
            ctx.request_repaint();
        }
        None
    }

    /// The reorder refusals of document `doc` are done with (a new drag began, or a move was
    /// made).
    pub fn reorder_resolve(&mut self, doc: usize) {
        let Some(d) = self.docs.get(doc) else {
            return;
        };
        let key = problem_doc(d);
        let now = self.msgs.now;
        self.msgs.sync(
            |k| k.code == REORDER_REFUSED && k.doc == key,
            Vec::new(),
            now,
        );
    }

    /// The answer of `feature.move`: a refusal of the reorder is raised as a problem of the
    /// feature (its words say why, and what to do); a move that was made clears the refusals of
    /// that document.
    pub fn reorder_answered(&mut self, result: &Value) {
        let error = &result["error"];
        if result["ok"] == Value::Bool(true) {
            let done: Vec<usize> = (0..self.docs.len()).collect();
            for i in done {
                self.reorder_resolve(i);
            }
            return;
        }
        if error["code"].as_str() != Some("reorder_breaks") {
            return;
        }
        let details = &error["details"];
        let Some(feature) = details["feature"].as_i64() else {
            return;
        };
        let doc_id = details["doc"].as_str().unwrap_or_default();
        let Some(i) = self
            .docs
            .iter()
            .position(|d| d.id.as_deref() == Some(doc_id))
        else {
            return;
        };
        let d = &self.docs[i];
        let order = d.features.iter().position(|f| f.id == feature).unwrap_or(0);
        let name = d
            .features
            .get(order)
            .map(|f| f.name.clone())
            .unwrap_or_else(|| "The feature".to_owned());
        let words = error["message"].as_str().unwrap_or_default();
        let report = Report {
            key: ProblemKey {
                code: REORDER_REFUSED,
                doc: problem_doc(d),
                subject: Subject::Feature(feature),
            },
            severity: Severity::Warning,
            title: format!("{name} was not moved"),
            text: format!("{words} It stays where it was."),
            order,
            fix: None,
        };
        let now = self.msgs.now;
        self.msgs.raise(report, now);
        self.notify(Severity::Warning, format!("{name} was not moved: {words}"));
    }
}

#[cfg(test)]
mod tests {
    use super::{drop_index, drop_slot, slot_at};
    use eframe::egui::{Rect, pos2};

    #[test]
    fn a_drop_moves_the_feature_to_the_place_between_the_rows() {
        // down: from 0 to after row 2 is place 2
        assert_eq!(drop_index(0, drop_slot(2, false)), Some(2));
        // up: from 3 to before row 1 is place 1
        assert_eq!(drop_index(3, drop_slot(1, true)), Some(1));
        // on itself, or just under the row above it: it stays
        assert_eq!(drop_index(2, drop_slot(2, true)), None);
        assert_eq!(drop_index(2, drop_slot(2, false)), None);
        assert_eq!(drop_index(2, drop_slot(1, false)), None);
        assert_eq!(drop_index(2, drop_slot(3, true)), None);
    }

    #[test]
    fn the_slot_follows_the_pointer_over_the_rows_and_past_their_ends() {
        let row = |k: f32| Rect::from_min_max(pos2(0.0, 20.0 * k), pos2(100.0, 20.0 * k + 20.0));
        let rows = [(0, row(0.0)), (1, row(1.0)), (2, row(2.0))];
        assert_eq!(slot_at(&rows, 25.0).map(|s| s.1), Some(1));
        assert_eq!(slot_at(&rows, 35.0).map(|s| s.1), Some(2));
        assert_eq!(slot_at(&rows, -5.0).map(|s| s.1), Some(0));
        assert_eq!(slot_at(&rows, 500.0).map(|s| s.1), Some(3));
        assert!(slot_at(&[], 5.0).is_none());
    }
}
