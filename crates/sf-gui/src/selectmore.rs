//! Selecting more than one click finds in the 3D view: a selection box (left to right a window,
//! which takes what lies wholly inside; right to left a crossing, which also takes what its sides
//! cut), and "Select other", a list of everything under the pointer front to back, hidden things
//! too, to pick one that lies behind another. Both follow the selection filter. The geometry is
//! `sf_viewport::select`, on the processor, so it works the same with and without a graphics card.

use eframe::egui::{self, Pos2, Rect, Stroke, WidgetInfo, WidgetType};
use sf_viewport::Element;
use sf_viewport::select::{Mode, picks_under, window_select};

use crate::docs::{Kind, Sel};
use crate::selection::Filter;
use crate::shell::Shell;

/// How far the pointer must move before a press becomes a selection box, in pixels.
const BOX_MIN_PX: f64 = 3.0;

/// The state of box selection and of the Select other list.
#[derive(Debug, Clone, Default)]
pub struct State {
    /// A left drag in the 3D view draws a selection box instead of turning the view (Ctrl and a
    /// left drag always does).
    pub box_mode: bool,
    /// The box being drawn: the view, where the press was (window points), and whether it adds
    /// to the selection.
    band: Option<(usize, Pos2, bool)>,
    /// Where the 3D view's menu was opened: the view and the pointer (window points).
    menu_at: Option<(usize, Pos2)>,
    /// The Select other list that is open.
    pub other: Option<Other>,
    /// The row of the list under the pointer, lit in the view.
    list_hover: Option<(usize, Sel)>,
}

/// The Select other list: what was under the pointer in which view, and where it opens.
#[derive(Debug, Clone, PartialEq)]
pub struct Other {
    pub view: usize,
    pub at: Pos2,
    pub items: Vec<Sel>,
}

/// The pointer in the view's picture (pixels of the picture, from its top left corner).
fn to_px(ctx: &egui::Context, rect: Rect, p: Pos2) -> (f64, f64) {
    let ppp = ctx.pixels_per_point();
    (
        f64::from((p.x - rect.min.x) * ppp),
        f64::from((p.y - rect.min.y) * ppp),
    )
}

fn picture_size(ctx: &egui::Context, rect: Rect) -> (f64, f64) {
    let ppp = ctx.pixels_per_point();
    (
        f64::from(((rect.width() * ppp).round() as u32).max(1)),
        f64::from(((rect.height() * ppp).round() as u32).max(1)),
    )
}

/// A face, an edge or a body in words, for the list.
pub fn name_of(shell: &Shell, view: usize, s: Sel) -> String {
    let body = shell
        .docs
        .get(view)
        .and_then(|d| d.body(s.0))
        .map_or_else(|| format!("body {}", s.0), |b| b.name.clone());
    match s.1 {
        Some(Element::Face(k)) => format!("Face {k} of {body}"),
        Some(Element::Edge(k)) => format!("Edge {k} of {body}"),
        None => format!("{body} (whole)"),
    }
}

/// The filter and the box-select switch, for the quick-access row. The switch sits in the
/// filter's list (the row has no room for another button on a small screen); the list's words say
/// when it is on.
pub fn quick_controls(ui: &mut egui::Ui, filter: &mut Filter, box_mode: &mut bool) {
    let text = if *box_mode {
        format!("Select: {}, box", filter.label())
    } else {
        format!("Select: {}", filter.label())
    };
    let r = egui::ComboBox::from_id_salt("select filter")
        .selected_text(text)
        .show_ui(ui, |ui| {
            for f in Filter::ALL {
                if ui.selectable_label(*filter == f, f.label()).clicked() {
                    *filter = f;
                }
            }
            ui.separator();
            let on = *box_mode;
            let b = ui.add(egui::Button::selectable(on, "Box select"));
            b.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, true, on, "Box select"));
            let b = crate::tips::on(b, "view:Box select", "Box select", None);
            if b.clicked() {
                *box_mode = !on;
            }
        });
    r.response
        .widget_info(|| WidgetInfo::labeled(WidgetType::ComboBox, true, "Selection filter"));
    crate::tips::on(
        r.response,
        "view:Selection filter",
        "Selection filter",
        None,
    );
}

impl Shell {
    /// A left drag in the 3D view `i` that draws a selection box: begun with the box switch on or
    /// with Ctrl held (not with Shift, which moves the view), chosen when the button is let go.
    /// True while a box is being drawn, so the view is not turned.
    pub fn box_pointer(
        &mut self,
        ui: &egui::Ui,
        i: usize,
        resp: &egui::Response,
        rect: Rect,
    ) -> bool {
        let (ctrl, shift, down) = ui.input(|inp| {
            (
                inp.modifiers.ctrl || inp.modifiers.command,
                inp.modifiers.shift,
                inp.pointer.primary_down(),
            )
        });
        if resp.drag_started_by(egui::PointerButton::Primary)
            && !shift
            && (self.select_more.box_mode || ctrl)
            && let Some(from) = ui.input(|inp| inp.pointer.press_origin())
        {
            self.select_more.band = Some((i, from, ctrl));
        }
        let Some((view, from, adding)) = self.select_more.band else {
            return false;
        };
        if view != i {
            return false;
        }
        if resp.drag_stopped() || !down {
            self.select_more.band = None;
            let to = resp
                .interact_pointer_pos()
                .or_else(|| ui.input(|inp| inp.pointer.latest_pos()));
            if let Some(to) = to {
                self.box_select(ui.ctx(), i, rect, from, to, adding);
            }
        }
        true
    }

    /// Select what the box from `from` to `to` (window points) holds in view `i`: a window when
    /// drawn left to right, a crossing when drawn right to left; faces, edges or bodies as the
    /// filter says. `adding` keeps what was selected.
    pub fn box_select(
        &mut self,
        ctx: &egui::Context,
        i: usize,
        rect: Rect,
        from: Pos2,
        to: Pos2,
        adding: bool,
    ) {
        let (a, b) = (to_px(ctx, rect, from), to_px(ctx, rect, to));
        if (a.0 - b.0).abs() < BOX_MIN_PX && (a.1 - b.1).abs() < BOX_MIN_PX {
            return;
        }
        let (w, h) = picture_size(ctx, rect);
        let mode = Mode::from_drag(a.0, b.0);
        let Some(d) = self.docs.get(i) else { return };
        let grain = self.select_filter.grain(d.kind == Kind::Assembly);
        let found = window_select(
            d.bodies
                .iter()
                .filter(|b| !d.hidden.contains(&b.id) && !crate::printbed::is_bed(b.id)),
            &d.camera,
            w,
            h,
            [a.0, a.1, b.0, b.1],
            mode,
            grain,
        );
        let mut set = if adding { d.selected_set() } else { Vec::new() };
        for s in &found {
            if !set.contains(s) {
                set.push(*s);
            }
        }
        if set.is_empty() {
            self.docs[i].select(None);
        } else {
            self.docs[i].select_all(set);
        }
        let how = match mode {
            Mode::Window => "Window",
            Mode::Crossing => "Crossing",
        };
        self.status = if found.is_empty() {
            format!("{how}: nothing inside")
        } else {
            format!("{how} selected {}", crate::selection::describe(&found))
        };
        self.log.push(format!("box select {how} {}", found.len()));
    }

    /// Remember where the 3D view's menu was opened (a right click at `at`, window points), for
    /// Select other.
    pub fn select_other_note(&mut self, i: usize, at: Option<Pos2>) {
        self.select_more.menu_at = at.map(|p| (i, p));
    }

    /// Open the Select other list for view `i` at `at` (window points): everything under the
    /// pointer there, front to back, as the filter lets it be picked.
    pub fn select_other_open(&mut self, ctx: &egui::Context, i: usize, rect: Rect, at: Pos2) {
        let Some(d) = self.docs.get(i) else { return };
        let (w, h) = picture_size(ctx, rect);
        let (x, y) = to_px(ctx, rect, at);
        let under: Vec<Sel> = picks_under(
            d.bodies
                .iter()
                .filter(|b| !d.hidden.contains(&b.id) && !crate::printbed::is_bed(b.id)),
            &d.camera,
            w,
            h,
            x,
            y,
            f64::from(crate::selection::EDGE_REACH),
        )
        .into_iter()
        .map(|p| (p.body, Some(p.element)))
        .collect();
        let items = crate::selection::others(self.select_filter, d.kind == Kind::Assembly, &under);
        self.status = if items.is_empty() {
            "Nothing under the pointer to select".to_owned()
        } else {
            format!("{} things under the pointer", items.len())
        };
        self.select_more.other = (!items.is_empty()).then_some(Other { view: i, at, items });
        self.select_more.list_hover = None;
    }

    /// The entry of the 3D view's menu that opens the Select other list where the menu was opened.
    pub fn select_other_menu(&mut self, ui: &mut egui::Ui, i: usize, rect: Rect) {
        let at = self
            .select_more
            .menu_at
            .filter(|(v, _)| *v == i)
            .map(|(_, p)| p);
        let b = ui.add_enabled(at.is_some(), egui::Button::new("Select other..."));
        b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, at.is_some(), "Select other"));
        let b = crate::tips::on(b, "view:Select other", "Select other", None);
        if b.clicked()
            && let Some(at) = at
        {
            self.select_other_open(ui.ctx(), i, rect, at);
            ui.close();
        }
    }

    /// The row of the Select other list under the pointer lights up in the view (called before
    /// the view is drawn).
    pub fn select_other_hover(&mut self, i: usize) {
        if let Some((v, s)) = self.select_more.list_hover
            && v == i
        {
            self.docs[i].hover(Some(s));
        }
    }

    /// What is drawn over view `i`: the selection box being drawn, and the Select other list.
    pub fn select_more_overlay(&mut self, ui: &mut egui::Ui, rect: Rect, i: usize) {
        if let Some((view, from, _)) = self.select_more.band
            && view == i
            && let Some(to) = ui.input(|inp| inp.pointer.latest_pos())
        {
            let r = Rect::from_two_pos(from, to);
            let painter = ui.painter_at(rect);
            let window = to.x >= from.x;
            // (the look's accent for a window, its success green for a crossing: told apart by
            // colour as well as by the solid or dashed edge)
            let t = crate::theme::tokens_of(ui);
            let (colour, word) = if window {
                (t.accent, "Window")
            } else {
                (t.success, "Crossing")
            };
            painter.rect_filled(r, 0.0, colour.gamma_multiply(0.12));
            let stroke = Stroke::new(1.5, colour);
            if window {
                painter.rect_stroke(r, 0.0, stroke, egui::StrokeKind::Middle);
            } else {
                let c = [
                    r.left_top(),
                    r.right_top(),
                    r.right_bottom(),
                    r.left_bottom(),
                    r.left_top(),
                ];
                for w in c.windows(2) {
                    painter.extend(egui::Shape::dashed_line(&[w[0], w[1]], stroke, 6.0, 4.0));
                }
            }
            painter.text(
                to + egui::vec2(10.0, 10.0),
                egui::Align2::LEFT_TOP,
                word,
                egui::FontId::proportional(12.0),
                colour,
            );
        }
        self.select_other_window(ui.ctx(), i);
    }

    fn select_other_window(&mut self, ctx: &egui::Context, i: usize) {
        let Some(other) = self.select_more.other.clone() else {
            return;
        };
        if other.view != i {
            return;
        }
        let selected = self
            .docs
            .get(i)
            .map(|d| d.selected_set())
            .unwrap_or_default();
        let names: Vec<String> = other.items.iter().map(|s| name_of(self, i, *s)).collect();
        let adding =
            ctx.input(|inp| inp.modifiers.ctrl || inp.modifiers.command || inp.modifiers.shift);
        let mut hovered = None;
        let mut chosen = None;
        let mut close = false;
        egui::Window::new("Select other")
            .id(egui::Id::new("select other list"))
            .default_pos(other.at + egui::vec2(12.0, 12.0))
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.label("Under the pointer, front to back:");
                for (s, name) in other.items.iter().zip(&names) {
                    let r = ui.selectable_label(selected.contains(s), name);
                    let r = crate::tips::on(r, "view:Select other item", name, None);
                    if r.hovered() {
                        hovered = Some(*s);
                    }
                    if r.clicked() {
                        chosen = Some(*s);
                    }
                }
                ui.separator();
                let c = ui.button("Close");
                let c = crate::tips::on(c, "view:Select other close", "Close", None);
                if c.clicked() {
                    close = true;
                }
            });
        self.select_more.list_hover = hovered.map(|s| (i, s));
        if let Some(s) = chosen {
            if adding {
                self.docs[i].toggle_select(s);
            } else {
                self.docs[i].select(Some(s));
                close = true;
            }
            self.status = format!("Selected {}", name_of(self, i, s));
            self.log.push(format!("select other {s:?}"));
        }
        if close {
            self.select_more.other = None;
            self.select_more.list_hover = None;
            if let Some(d) = self.docs.get_mut(i) {
                d.hover(None);
            }
        }
    }
}
