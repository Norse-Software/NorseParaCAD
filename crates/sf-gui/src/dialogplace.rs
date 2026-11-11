//! Where dialogs and floating windows open: in the middle of the view (or inside it), never over
//! the ribbon tabs or the panels beside the view. Also which modal dialogs may stand open together
//! and what Esc closes.

use eframe::egui::{self, Align2, Pos2, Rect, Vec2};

use crate::shell::Shell;

/// The room a file dialog is given: about 60 per cent of the window, not below 520 by 380 points
/// and never more than the window.
pub fn file_dialog_size(window: Rect) -> Vec2 {
    let w = (window.width() * 0.6)
        .max(520.0)
        .min(window.width().max(1.0));
    let h = (window.height() * 0.6)
        .max(380.0)
        .min(window.height().max(1.0));
    egui::vec2(w, h)
}

/// The top left corner of a window of `size` in the middle of `area`, kept inside `area` (and its
/// top left when it is larger).
pub fn centred_in(area: Rect, size: Vec2) -> Pos2 {
    let c = area.center() - size / 2.0;
    egui::pos2(
        c.x.min(area.right() - size.x).max(area.left()),
        c.y.min(area.bottom() - size.y).max(area.top()),
    )
}

/// How far under the top of the view a dialog at its right side starts: below the view cube and
/// its buttons.
pub const UNDER_CUBE: f32 = 224.0;

impl Shell {
    /// Where a dialog may open: the 3D view of the document in front, or else (when there is no
    /// view, or it is too small to hold a dialog) the central area, or the window when nothing has
    /// been drawn yet. The flag says it is the view.
    pub fn dialog_room(&self) -> (Rect, bool) {
        let valid = |r: Rect, w: f32, h: f32| r.is_finite() && r.width() >= w && r.height() >= h;
        let view = (!self.drawing_in_front() && !self.cam_in_front() && !self.home)
            .then(|| self.viewport_rects.get(&self.active).copied())
            .flatten()
            .filter(|r| valid(*r, 340.0, 260.0));
        if let Some(v) = view {
            return (v, true);
        }
        let fallback = Some(self.central)
            .filter(|r| valid(*r, 40.0, 40.0))
            .or(Some(self.screen).filter(|r| valid(*r, 40.0, 40.0)))
            .unwrap_or_else(|| {
                Rect::from_min_size(egui::pos2(0.0, 120.0), egui::vec2(900.0, 640.0))
            });
        (fallback, false)
    }

    pub fn dialog_area(&self) -> Rect {
        self.dialog_room().0
    }

    /// The rectangle a window is kept in: the view, or the whole window when there is no view
    /// big enough (a window kept to a small area would be squeezed and scroll).
    fn keep_in(&self, area: Rect, is_view: bool) -> Rect {
        if is_view || !self.screen.is_finite() || self.screen.width() < 40.0 {
            area
        } else {
            self.screen
        }
    }

    /// `w` opened in the middle of the view and kept inside it.
    pub fn centred<'a>(&self, w: egui::Window<'a>) -> egui::Window<'a> {
        let (area, is_view) = self.dialog_room();
        w.pivot(Align2::CENTER_CENTER)
            .default_pos(area.center())
            .constrain_to(self.keep_in(area, is_view))
    }

    /// Like `centred`, for a tall window (Settings, Rules, the catalogue): it opens in the middle
    /// of the view but may use the whole window, so a small view does not squeeze it.
    pub fn centred_tall<'a>(&self, w: egui::Window<'a>) -> egui::Window<'a> {
        let (area, _) = self.dialog_room();
        let keep = if self.screen.is_finite() && self.screen.width() > 40.0 {
            self.screen
        } else {
            area
        };
        w.pivot(Align2::CENTER_CENTER)
            .default_pos(area.center())
            .constrain_to(keep)
    }

    /// `w` opened at the right side of the view, under the view cube and its buttons (a feature
    /// dialog: the model stays in sight and the corner of the cube is free).
    pub fn at_view_right<'a>(&self, w: egui::Window<'a>) -> egui::Window<'a> {
        let (area, is_view) = self.dialog_room();
        let down = if is_view { UNDER_CUBE } else { 12.0 };
        w.pivot(Align2::RIGHT_TOP)
            .default_pos(area.right_top() + egui::vec2(-2.0, down))
            .constrain_to(self.keep_in(area, is_view))
    }

    /// `w` opened at the bottom right of the view and kept inside it (a floating window that
    /// belongs to the model, like the flat pattern: it never covers the document tabs).
    pub fn at_view_bottom_right<'a>(&self, w: egui::Window<'a>) -> egui::Window<'a> {
        let (area, is_view) = self.dialog_room();
        w.pivot(Align2::RIGHT_BOTTOM)
            .default_pos(area.right_bottom() - egui::vec2(12.0, 12.0))
            .constrain_to(self.keep_in(area, is_view))
    }

    /// The modal dialogs that stand open now, in a fixed order: file, New, Material, Sketch plane,
    /// the window of an assembly operation (pattern, copy, mirror, replace, joint) and the dialog
    /// of a constraint or a moved component (Mate, Flush, Angle, Tangent, Insert, Move Component).
    fn modal_now(&self) -> [bool; 6] {
        [
            self.picking.is_some(),
            self.new_open,
            self.material_open,
            self.plane_open,
            self.ops.win.is_some(),
            self.dialog
                .as_ref()
                .is_some_and(|d| d.spec.target == crate::featuredlg::Target::Assembly),
        ]
    }

    /// Run at the start of a frame: a modal dialog that has just opened closes the other ones, so
    /// they do not stack. (A file dialog opened by a field of a window, to choose its file, leaves
    /// that window open.)
    pub fn modal_tick(&mut self) {
        let now = self.modal_now();
        let fresh = (0..6).find(|&k| now[k] && !self.modal_seen[k]);
        if let Some(keep) = fresh {
            let browse = keep == 0
                && self
                    .picking
                    .as_ref()
                    .is_some_and(|p| p.purpose == crate::files::Purpose::Model);
            if keep != 0 {
                self.picking = None;
            }
            if keep != 1 {
                self.new_open = false;
            }
            if keep != 2 {
                self.material_open = false;
            }
            if keep != 3 {
                self.plane_open = false;
            }
            if keep != 4 && !browse {
                self.ops.win = None;
            }
            if keep != 5 && !browse && now[5] {
                self.dialog = None;
            }
        }
        self.modal_seen = self.modal_now();
    }

    /// A modal dialog is up, so that keys that would start another one are left alone.
    pub fn modal_open(&self) -> bool {
        self.modal_now()[..4].iter().any(|b| *b)
    }

    /// Esc: close the dialog on top. Returns whether there was one.
    pub fn close_topmost_dialog(&mut self) -> bool {
        if self.picking.is_some() {
            self.picking = None;
        } else if self.new_open {
            self.new_open = false;
        } else if self.material_open {
            self.material_open = false;
        } else if self.plane_open {
            self.plane_open = false;
        } else {
            return false;
        }
        true
    }

    /// Esc, for the floating windows of the tools: close the one that is open.
    pub fn close_floating_window(&mut self) -> bool {
        if self.section_open {
            self.close_section();
        } else if self.settings_open {
            self.settings_open = false;
        } else if self.about_open {
            self.about_open = false;
        } else if self.sheet_open {
            self.sheet_open = false;
        } else if self.appearance_open {
            self.appearance_open = false;
        } else if self.bom.is_some() {
            self.bom = None;
        } else if self.overlaps.is_some() {
            self.overlaps = None;
        } else if !self.machine_close() {
            return false;
        }
        true
    }
}
