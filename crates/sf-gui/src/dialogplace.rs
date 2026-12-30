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

/// How wide the corner of the view the view cube and its buttons take is (from the view's right
/// edge), in points: a window whose room ends further left than this is clear of the cube.
pub const CUBE_CORNER: f32 = 200.0;

/// The least room a window at the side of the view is given beside the floating layout's cards:
/// when the view less the cards is narrower or lower, the window may lie over a card.
pub const LEAST_SIDE: egui::Vec2 = egui::vec2(340.0, 260.0);

/// The least height of the middle of the window (under the ribbon, above the status bar) that a
/// window too big for the view is kept in; when the middle is lower it may use the whole window.
pub const LEAST_KEEP: f32 = 240.0;

/// The least room under the view cube in which a feature dialog at the right of the view still
/// opens under the cube, its fields scrolling (the title, two lines of fields, the buttons and
/// the lines under them; the classic layout at 1280x720 leaves about 205); in a lower room it
/// opens higher up, over the cube, as before.
pub const LEAST_UNDER_CUBE: f32 = 190.0;

/// The room for the windows that open at the side of the view, in the floating layout: the view
/// less the cards that float over it (`cards`: their places now). The cards at the right go first
/// (the windows open there), then those at the left, each only while `least` room is left; the
/// room ends above the document tabs' card at the bottom of the view.
pub fn beside_cards(view: Rect, cards: &[Rect], least: Vec2) -> Rect {
    let gap = crate::theme::space::MD;
    let mut room = view;
    for right in [true, false] {
        let mut cut = room;
        for c in cards.iter().filter(|c| c.intersects(view)) {
            if (c.center().x >= view.center().x) != right {
                continue;
            }
            if right {
                cut.max.x = cut.max.x.min(c.left() - gap);
            } else {
                cut.min.x = cut.min.x.max(c.right() + gap);
            }
        }
        if cut.width() >= least.x {
            room = cut;
        }
    }
    let bottom = view.bottom() - crate::floating::INSET - crate::floating::TABS_ROOM;
    if bottom - room.top() >= least.y {
        room.max.y = bottom;
    }
    room
}

impl Shell {
    /// Where a dialog may open: the 3D view of the document in front, or else (when there is no
    /// view, or it is too small to hold a dialog) the central area, or the window when nothing has
    /// been drawn yet. The flag says it is the view.
    pub fn dialog_room(&self) -> (Rect, bool) {
        let valid = |r: Rect, w: f32, h: f32| r.is_finite() && r.width() >= w && r.height() >= h;
        let view = (!self.drawing_in_front() && !self.cam_in_front() && !self.home)
            .then(|| self.viewport_rects.get(&self.active).copied())
            .flatten()
            // (with the Sculpt tab's brush bar over the picture, the view is the two: a view
            // made lower by the bar was too small for the room, and the windows of the tab
            // opened over the ribbon or on the cards)
            .map(|r| match self.sculpt.bar_rect {
                Some(b) if self.sculpt_bar_shown(self.active) => r.union(b),
                _ => r,
            })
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

    /// Where a window at the side of the view opens and is kept: the dialog room, and in the
    /// floating layout over a view the part of it the cards and the pills of the folded ones
    /// leave free ([`beside_cards`]).
    pub fn side_room(&self) -> (Rect, bool) {
        self.side_room_of(true)
    }

    /// [`Shell::side_room`], beside the pills of the folded cards too (`pills`) or beside the
    /// open cards only. A window whose body scrolls under the view cube (a feature dialog) is
    /// put flush right in the cube's corner as in the classic layout, over a pill there (real
    /// window run 6: at 1280x720 the Agent pill under the cube pushed the Hole dialog left of
    /// the cube, over the model).
    pub fn side_room_of(&self, pills: bool) -> (Rect, bool) {
        let (area, is_view) = self.dialog_room();
        if is_view && self.layout == crate::theme::Layout::Floating {
            let cards = if pills {
                crate::floating::over_view_rects(&self.cards)
            } else {
                crate::floating::shown_rects(&self.cards)
            };
            return (beside_cards(area, &cards, LEAST_SIDE), true);
        }
        (area, is_view)
    }

    /// The room of a feature dialog at the right of the view ([`Shell::at_view_right_scrolling`]):
    /// the view, or in the floating layout the part the open cards and the document tabs leave.
    pub fn scrolling_room(&self) -> Rect {
        self.side_room_of(false).0
    }

    /// Where a window about `height` tall and `width` wide at the right side of the view opens:
    /// the room it is kept in and the x of its right edge. That is the side room and its right
    /// edge, unless the window does not fit under the view cube there: then it opens near the
    /// top left of the cube's corner (just left of the corner, else at the left of the room),
    /// kept left of the corner, where that lies over none of the model (real-window run 5: the
    /// Hole dialog and the Stress check at 1280x720 opened flush right, over the cube). Where
    /// every such place would lie over the model, it stays at the right: faces and edges are
    /// picked in the model while such a window is open, and the cube is only covered.
    fn right_place(&self, height: f32, width: f32, pills: bool) -> (Rect, f32, bool) {
        let (side, is_view) = self.side_room_of(pills);
        let view = self.dialog_room().0;
        let at_cube = side.right() > view.right() - CUBE_CORNER;
        let x = view.right() - CUBE_CORNER - crate::theme::space::SM;
        if !(is_view && at_cube && UNDER_CUBE + height > side.height())
            || x - side.left() < LEAST_SIDE.x
        {
            return (side, side.right(), is_view);
        }
        let width = width.max(1.0);
        let top = side.top() + 12.0;
        let at_left = side.left() + width + 4.0;
        let clear = |r: f32| {
            r <= x && r - width >= side.left() - 0.5 && !self.over_model(r, top, width, height)
        };
        match [x, at_left].into_iter().find(|r| clear(*r)) {
            Some(right) => {
                let mut room = side;
                room.max.x = x;
                (room, right, is_view)
            }
            None => (side, side.right(), is_view),
        }
    }

    /// The 3D view of the document in front, however small.
    fn small_view(&self) -> Option<Rect> {
        (!self.drawing_in_front() && !self.cam_in_front() && !self.home)
            .then(|| self.viewport_rects.get(&self.active).copied())
            .flatten()
            .filter(|r| r.is_finite())
    }

    /// A window `width` by `height` with its top right corner at (`right`, `top`) lies over the
    /// model of the document in front (with a small gap round it).
    fn over_model(&self, right: f32, top: f32, width: f32, height: f32) -> bool {
        let at = Rect::from_min_max(
            egui::pos2(right - width, top),
            egui::pos2(right, top + height),
        );
        self.model_on_screen()
            .is_some_and(|m| at.intersects(m.expand(crate::theme::space::SM)))
    }

    /// Where the model of the document in front is seen in its 3D view (points), if it has one.
    fn model_on_screen(&self) -> Option<Rect> {
        let view = self.viewport_rects.get(&self.active).copied()?;
        let doc = self.docs.get(self.active)?;
        let b = doc.shown_bounds()?;
        let s = doc.camera.screen_box(
            b,
            f64::from(view.width().max(1.0)),
            f64::from(view.height().max(1.0)),
        )?;
        let r = Rect::from_min_max(
            egui::pos2(view.left() + s[0] as f32, view.top() + s[1] as f32),
            egui::pos2(view.left() + s[2] as f32, view.top() + s[3] as f32),
        );
        r.is_finite().then_some(r.intersect(view))
    }

    /// How far under the top of its room a window at the right side of the view opens at most:
    /// under the view cube when the room reaches the cube's corner, else near the top.
    fn under_cube(&self, area: Rect, is_view: bool) -> f32 {
        let view = self.dialog_room().0;
        if is_view && area.right() > view.right() - CUBE_CORNER {
            UNDER_CUBE
        } else {
            12.0
        }
    }

    /// The rectangle a window is kept in: the view, or when there is no view big enough the
    /// middle of the window under the ribbon ([`Shell::tall_room`]: in the classic layout a
    /// window there would cover the quick bar and the ribbon, run 3 at 150 % in 1280x720), and
    /// the whole window only when even that is lower than [`LEAST_KEEP`] (a window kept to a
    /// small area would be squeezed and scroll).
    fn keep_in(&self, area: Rect, is_view: bool) -> Rect {
        if is_view || !self.screen.is_finite() || self.screen.width() < 40.0 {
            return area;
        }
        let tall = self.tall_room();
        if tall.is_finite() && tall.height() >= LEAST_KEEP {
            tall
        } else {
            self.screen
        }
    }

    /// The rectangle a window opened by [`Shell::at_view_right`] (or its `_fitting` form) is kept
    /// in: the view, or the whole window when there is no view big enough.
    pub fn view_window_keep(&self) -> Rect {
        let (area, is_view) = self.side_room();
        self.keep_in(area, is_view)
    }

    /// Like `centred_tall`, for a window (`id`) whose size egui remembers from the frame before:
    /// kept in the middle of the window (under the ribbon, above the status bar) while it fits
    /// there, else in the whole window (kept to a lower middle, egui would cut off its end).
    pub fn centred_fitting<'a>(
        &self,
        ctx: &egui::Context,
        w: egui::Window<'a>,
        id: egui::Id,
    ) -> egui::Window<'a> {
        let (area, _) = self.dialog_room();
        let high = ctx.memory(|m| m.area_rect(id)).map_or(0.0, |r| r.height());
        let middle = self.central;
        let keep = if middle.is_finite() && middle.width() > 40.0 && high <= middle.height() {
            middle
        } else if self.screen.is_finite() && self.screen.width() > 40.0 {
            self.screen
        } else {
            area
        };
        // (across: in the middle of the part of the view the floating layout's cards leave free)
        let at = egui::pos2(
            self.side_room().0.center().x,
            area.center().y.clamp(keep.top(), keep.bottom()),
        );
        w.id(id)
            .pivot(Align2::CENTER_CENTER)
            .default_pos(at)
            .constrain_to(keep)
    }

    /// How tall the body of a window placed by [`Shell::centred_fitting`] may be before it
    /// scrolls (a long list of settings at 150 % in 1280x720 is taller than the whole window):
    /// the middle of the window (under the ribbon, above the status bar) less the window's title
    /// bar and the frame's margins, or the whole window when the middle is lower than
    /// [`LEAST_KEEP`]. The body goes in a `ScrollArea` with this as its `max_height` and its
    /// `min_scrolled_height`, so the window is as tall as its room before it scrolls (egui then
    /// keeps it whole by moving it up) and its end is never cut off.
    pub fn centred_body_room(&self, ctx: &egui::Context) -> f32 {
        let screen = if self.central.is_finite() && self.central.height() >= LEAST_KEEP {
            self.central
        } else if self.screen.is_finite() && self.screen.width() > 40.0 {
            self.screen
        } else {
            ctx.content_rect()
        };
        let style = ctx.global_style();
        let title = style.text_styles[&egui::TextStyle::Heading].size
            + 2.0 * style.spacing.item_spacing.y
            + 4.0 * style.spacing.window_margin.topf();
        (screen.height() - title - 2.0 * crate::theme::size::WINDOW_MARGIN).max(120.0)
    }

    /// The rectangle a tool's window (`id`) that opens at a corner of the view (the Sculpt
    /// tab's) is kept in, by its size as egui remembers it: the room beside the floating
    /// layout's cards ([`Shell::side_room`]) while it fits there, else the view while it fits
    /// there, else the whole window (kept to a lower view, egui would cut off its end and its
    /// buttons).
    pub fn tool_window_keep(&self, ctx: &egui::Context, id: egui::Id) -> Rect {
        let (area, is_view) = self.dialog_room();
        let size = ctx
            .memory(|m| m.area_rect(id))
            .map_or(Vec2::ZERO, |r| r.size());
        let side = self.side_room().0;
        if is_view && size.x <= side.width() + 0.5 && size.y <= side.height() + 0.5 {
            side
        } else if is_view && size.y <= area.height() {
            area
        } else if self.screen.is_finite() && self.screen.width() > 40.0 {
            self.screen
        } else {
            area
        }
    }

    /// `w` opened in the middle of the view and kept inside it (in the floating layout: in the
    /// middle of the part of the view the cards leave free, [`Shell::side_room`]).
    pub fn centred<'a>(&self, w: egui::Window<'a>) -> egui::Window<'a> {
        let (area, is_view) = self.dialog_room();
        let middle = self.side_room().0.center();
        w.pivot(Align2::CENTER_CENTER)
            .default_pos(middle)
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

    /// The rectangle a tall window that stands over the model (the catalogue) is kept in: in the
    /// classic layout the whole width of the window, from under the ribbon to above the status
    /// bar, so the ribbon's groups and the status line stay in sight and usable (run 3: at
    /// 1280x720 the catalogue lay over the Modify group, at 1600x900 over the status bar); in the
    /// floating layout also above the document tabs' card at the bottom of the view (run 5: the
    /// catalogue, kept in the whole window, lay over the tabs and the status bar), while that
    /// leaves at least [`LEAST_KEEP`]; on the start screen, or before the middle has been drawn,
    /// the whole window.
    pub fn tall_room(&self) -> Rect {
        let screen_ok = self.screen.is_finite() && self.screen.width() > 40.0;
        let middle_ok = self.central.is_finite()
            && self.central.width() > 40.0
            && self.central.height() > 160.0;
        if middle_ok && !self.home {
            let x = if screen_ok {
                self.screen.x_range()
            } else {
                self.central.x_range()
            };
            let mut y = self.central.y_range();
            if self.layout == crate::theme::Layout::Floating {
                let above_tabs =
                    self.central.bottom() - crate::floating::INSET - crate::floating::TABS_ROOM;
                if above_tabs - self.central.top() >= LEAST_KEEP {
                    y.max = above_tabs;
                }
            }
            Rect::from_x_y_ranges(x, y)
        } else if screen_ok {
            self.screen
        } else {
            self.dialog_area()
        }
    }

    /// Like `centred_tall`, kept in [`Shell::tall_room`]: it opens in the middle of the view and
    /// never lies over the ribbon or the status bar of the classic layout.
    pub fn centred_under_ribbon<'a>(&self, w: egui::Window<'a>) -> egui::Window<'a> {
        let (area, _) = self.dialog_room();
        let keep = self.tall_room();
        let at = egui::pos2(
            area.center().x,
            area.center().y.clamp(keep.top(), keep.bottom()),
        );
        w.pivot(Align2::CENTER_CENTER)
            .default_pos(at)
            .constrain_to(keep)
    }

    /// `w` opened at the right side of the view, under the view cube and its buttons (a feature
    /// dialog: the model stays in sight and the corner of the cube is free).
    pub fn at_view_right<'a>(&self, w: egui::Window<'a>) -> egui::Window<'a> {
        let (area, is_view) = self.side_room();
        let down = self.under_cube(area, is_view);
        w.pivot(Align2::RIGHT_TOP)
            .default_pos(area.right_top() + egui::vec2(-2.0, down))
            .constrain_to(self.keep_in(area, is_view))
    }

    /// How tall the inside of a window at the right of the view may be before it scrolls: the
    /// whole view less the window's title bar and margins. egui keeps a window inside the view
    /// by pushing it up, but one taller than the view reaches under its bottom, where egui clips
    /// it, and what is there (the buttons at the end) could not be reached at all.
    pub fn view_window_room(&self, ctx: &egui::Context) -> f32 {
        let (area, is_view) = self.side_room();
        let keep = self.keep_in(area, is_view);
        let style = ctx.global_style();
        let title = style.text_styles[&egui::TextStyle::Heading].size
            + 2.0 * style.spacing.item_spacing.y
            + 4.0 * style.spacing.window_margin.topf();
        (keep.height() - title).max(120.0)
    }

    /// How far under the top of the dialog room a window about `height` tall opens at the right
    /// of the view: under the view cube when it fits there, else as far up as it must to fit (but
    /// not above the top of the room).
    pub fn view_right_down(&self, height: f32) -> f32 {
        let (area, _, is_view) = self.right_place(height, LEAST_SIDE.x, true);
        if !is_view {
            // near the top of the room it is kept in, higher when it would not fit (so it opens
            // where egui would push it, and does not jump)
            let keep = self.keep_in(area, is_view);
            return 12.0_f32
                .min(keep.bottom() - height - area.top())
                .max(keep.top() - area.top());
        }
        self.under_cube(area, is_view)
            .min(area.height() - height)
            .max(12.0)
    }

    /// Like [`Shell::view_right_down`] for a window whose body scrolls (a feature dialog): where
    /// it stays flush right in the cube's corner of the view and the room under the cube is at
    /// least [`LEAST_UNDER_CUBE`], it opens under the cube however tall it is, and its fields
    /// scroll in the room left under it (Tux, 2026-11-21, after real-window run 5: the Hole
    /// dialog at 1280x720 in the classic layout is not moved over the model and does not cover
    /// the cube; the cube stays in sight and takes clicks).
    fn view_right_down_scrolling(&self, height: f32, width: f32) -> f32 {
        // (the same place as the window is put at: with another width, a place left of the cube
        // could be clear of the model for one and not for the other)
        let (area, _, is_view) = self.right_place(height, width, false);
        if is_view
            && self.under_cube(area, is_view) == UNDER_CUBE
            && area.height() - UNDER_CUBE >= LEAST_UNDER_CUBE
        {
            return UNDER_CUBE;
        }
        if !is_view {
            return self.view_right_down(height);
        }
        self.under_cube(area, is_view)
            .min(area.height() - height)
            .max(12.0)
    }

    /// `at_view_right` for a window (`id`) about `height` tall that opens now (`opening`): it
    /// opens under the view cube when it fits there and higher up when it does not. egui keeps a
    /// window inside its room by pushing it up the frame after it has grown, and a window that
    /// jumps up as it opens moves its controls away from under the pointer. A window of the same
    /// id that stood somewhere before keeps that place when this one fits there. Gives the window
    /// and how far under the top of the room its top is.
    pub fn at_view_right_fitting<'a>(
        &self,
        ctx: &egui::Context,
        w: egui::Window<'a>,
        id: egui::Id,
        height: f32,
        opening: bool,
    ) -> (egui::Window<'a>, f32) {
        self.at_view_right_placed(ctx, w, id, height, opening, false)
    }

    /// [`Shell::at_view_right_fitting`] for a window whose body scrolls in the room under its
    /// top (the feature dialogs): flush right in the cube's corner it never opens higher than
    /// under the cube ([`Shell::view_right_down_scrolling`]), nor keeps a place from before that
    /// lies over the cube; the caller lets its fields scroll in what is left under that top.
    pub fn at_view_right_scrolling<'a>(
        &self,
        ctx: &egui::Context,
        w: egui::Window<'a>,
        id: egui::Id,
        height: f32,
        opening: bool,
    ) -> (egui::Window<'a>, f32) {
        self.at_view_right_placed(ctx, w, id, height, opening, true)
    }

    fn at_view_right_placed<'a>(
        &self,
        ctx: &egui::Context,
        w: egui::Window<'a>,
        id: egui::Id,
        height: f32,
        opening: bool,
        scrolling: bool,
    ) -> (egui::Window<'a>, f32) {
        if scrolling && id == egui::Id::new(crate::featureui::DIALOG_WINDOW) {
            return self.feature_dialog_at(ctx, w, id, height, opening);
        }
        // (a window too tall to open under the view cube is kept left of the cube's corner, so
        // that egui, which keeps its left edge as it grows after the first frame, does not let
        // it run over the cube)
        let width = ctx
            .memory(|m| m.area_rect(id))
            .map_or(LEAST_SIDE.x, |r| r.width());
        let (area, right, is_view) = self.right_place(height, width, !scrolling);
        let keep = self.keep_in(area, is_view);
        let moved = right < area.right() - 0.5
            || area.right() < self.side_room_of(!scrolling).0.right() - 0.5;
        let down = if scrolling {
            self.view_right_down_scrolling(height, width)
        } else {
            self.view_right_down(height)
        };
        // (a scrolling window held under the cube: a place from before higher up, over the cube,
        // is not kept)
        let held = scrolling && down >= UNDER_CUBE - 0.5;
        let height = if held {
            height.min(keep.bottom() - area.top() - down)
        } else {
            height
        };
        // (held under the cube as it opens, while egui still has the size of a taller dialog
        // before it: egui would keep that size in the room by pushing the window up over the
        // cube, so the frame is laid out again with the new size, and the window is shown under
        // the cube from its first frame)
        if held
            && opening
            && ctx
                .memory(|m| m.area_rect(id))
                .is_some_and(|r| r.height() > keep.bottom() - area.top() - down + 0.5)
        {
            ctx.request_discard("a feature dialog held under the view cube opens smaller");
        }
        // (put back under the cube once, in a frame soon after it opened; a window the person
        // moves later stays where they put it)
        let pending_id = id.with("under-cube-pending");
        if held && opening {
            ctx.data_mut(|m| m.insert_temp(pending_id, true));
        }
        let pending = held
            && ctx
                .data(|m| m.get_temp::<bool>(pending_id))
                .unwrap_or(false);
        if pending
            && ctx
                .memory(|m| m.area_rect(id))
                .is_some_and(|r| r.top() >= area.top() + down - 0.5)
        {
            ctx.data_mut(|m| m.remove::<bool>(pending_id));
        }
        let w = w
            .id(id)
            .pivot(Align2::RIGHT_TOP)
            .default_pos(egui::pos2(right - 2.0, area.top() + down))
            .constrain_to(keep);
        match ctx.memory(|m| m.area_rect(id)) {
            // held under the cube and pushed up over it as it opened (egui kept it in the room
            // by the size of the dialog before it): back under the cube once it fits there
            Some(r)
                if pending
                    && !opening
                    && r.top() < area.top() + down - 0.5
                    && r.height() <= keep.bottom() - area.top() - down + 0.5 =>
            {
                ctx.data_mut(|m| m.remove::<bool>(pending_id));
                (
                    w.current_pos(egui::pos2(right - 2.0, area.top() + down)),
                    down,
                )
            }
            // where it stood before, if this one fits there (a place left of the cube that now
            // lies over the model, after the model moved, is left for the one it opens at now)
            Some(r)
                if !opening
                    || (r.top() + height <= keep.bottom()
                        && (!held || r.top() >= area.top() + down - 0.5)
                        && ((r.right() - right).abs() < 1.0
                            || !self.over_model(r.right(), r.top(), width, height))) =>
            {
                (w, r.top() - area.top())
            }
            Some(r) if r.top() + height <= keep.bottom() => (
                w.current_pos(egui::pos2(right - 2.0, area.top() + down)),
                down,
            ),
            Some(r) => (
                w.current_pos(egui::pos2(
                    if moved || self.over_model(r.right(), area.top() + down, width, height) {
                        right - 2.0
                    } else {
                        r.right()
                    },
                    area.top() + down,
                )),
                down,
            ),
            None => (w, down),
        }
    }

    /// Where a feature dialog about `height` tall and `width` wide opens: never over the view
    /// cube, and where it can clear of the model. In order: whole under the cube at the right;
    /// whole at the far left; just left of the cube; under the cube with its fields scrolling;
    /// else, of the far left and under the cube, where it hides less of the model. Gives the
    /// pivot, the place of the pivot and the rectangle it is kept in.
    fn feature_place(&self, height: f32, width: f32) -> (Align2, egui::Pos2, Rect) {
        let (side, is_view) = self.side_room_of(false);
        let keep = self.keep_in(side, is_view);
        let Some(view) = self.small_view() else {
            let at = side.right_top() + egui::vec2(-2.0, self.view_right_down(height));
            return (Align2::RIGHT_TOP, at, keep);
        };
        let cube_left = view.right() - CUBE_CORNER - crate::theme::space::SM;
        // (the top of the room it is kept in, and near it)
        let high = side.top() + if is_view { 12.0 } else { 0.0 };
        let under = view.top() + UNDER_CUBE;
        let left_ok = side.left() + width + 4.0 <= cube_left;
        let far_left = (Align2::LEFT_TOP, egui::pos2(side.left() + 2.0, high), keep);
        // (a room that ends left of the cube: the floating layout's cards at the right)
        let past_cube = side.right() <= cube_left + 1.0;
        let right_top = if past_cube { high } else { under };
        let right = (
            Align2::RIGHT_TOP,
            egui::pos2(side.right() - 2.0, right_top),
            keep,
        );
        let tall = height.min(side.bottom() - high);
        let hides = |left: f32, top: f32, h: f32| -> f32 {
            let at = Rect::from_min_size(egui::pos2(left, top), egui::vec2(width, h));
            self.model_on_screen().map_or(0.0, |m| {
                let i = at.intersect(m.expand(crate::theme::space::SM));
                i.width().max(0.0) * i.height().max(0.0)
            })
        };
        let right_room = side.bottom() - right_top;
        let right_hides = hides(side.right() - width, right_top, height.min(right_room));
        if right_room >= height && right_hides <= 0.0 {
            return right;
        }
        let left_hides = hides(side.left() + 2.0, high, tall);
        if left_ok && left_hides <= 0.0 {
            return far_left;
        }
        if left_ok && hides(cube_left - width, high, tall) <= 0.0 {
            return (Align2::RIGHT_TOP, egui::pos2(cube_left - 2.0, high), keep);
        }
        let right_ok = right_room >= LEAST_UNDER_CUBE;
        match (left_ok, right_ok) {
            (true, true) if left_hides < right_hides => far_left,
            (_, true) => right,
            (true, false) => far_left,
            (false, false) => (
                Align2::RIGHT_TOP,
                egui::pos2(side.right() - 2.0, high),
                keep,
            ),
        }
    }

    /// Places the feature dialog (`id`) as it opens ([`Shell::feature_place`], or where the
    /// person last dragged it) and holds it there. Gives the window and how far under the top
    /// of its room its top is.
    fn feature_dialog_at<'a>(
        &self,
        ctx: &egui::Context,
        w: egui::Window<'a>,
        id: egui::Id,
        height: f32,
        opening: bool,
    ) -> (egui::Window<'a>, f32) {
        let area = self.scrolling_room();
        let last = ctx.memory(|m| m.area_rect(id));
        let width = last.map_or(LEAST_SIDE.x, |r| r.width());
        let placed_id = id.with("feature-place");
        let pending_id = id.with("feature-place-pending");
        let placed = ctx.data(|m| m.get_temp::<(Align2, egui::Pos2, Rect)>(placed_id));
        let (pivot, mut at, keep) = match placed {
            Some(p) if !opening => p,
            _ => self.feature_place(height, width),
        };
        let mut put = false;
        let mut pivot = pivot;
        if opening {
            put = true;
            if crate::dialogshell::moved_by_hand(ctx, id)
                && let Some(r) = last
            {
                // (where the person left it; higher only if too little of it would fit there)
                pivot = Align2::LEFT_TOP;
                at = egui::pos2(r.left(), r.top().min(keep.bottom() - LEAST_UNDER_CUBE));
            }
            // (the pointer of a dialog's own drag moves it from here on)
            ctx.data_mut(|m| m.insert_temp(placed_id, (pivot, at, keep)));
            ctx.data_mut(|m| m.insert_temp(pending_id, 3_u8));
        } else if let Some(left) = ctx.data(|m| m.get_temp::<u8>(pending_id))
            && left > 0
        {
            // (egui keeps a new window in its room by the size of the dialog before it: put
            // back once it has its own size)
            ctx.data_mut(|m| m.insert_temp(pending_id, left - 1));
            put = last
                .is_some_and(|r| r.top() < at.y - 0.5 && r.height() <= keep.bottom() - at.y + 0.5);
        }
        if last.is_some_and(|r| opening && r.height() > keep.bottom() - at.y + 0.5) {
            ctx.request_discard("a feature dialog opens smaller than the one before it");
        }
        let mut w = w.id(id).pivot(pivot).default_pos(at).constrain_to(keep);
        if put {
            w = w.current_pos(at);
        }
        let top = match last {
            Some(r) if !opening && !put => r.top(),
            _ => at.y,
        };
        (w, top - area.top())
    }

    /// `w` opened at the bottom right of the view and kept inside it (a floating window that
    /// belongs to the model, like the flat pattern: it never covers the document tabs).
    pub fn at_view_bottom_right<'a>(&self, w: egui::Window<'a>) -> egui::Window<'a> {
        let (area, is_view) = self.side_room();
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
        if let Some(p) = self.picking.as_mut() {
            // a New folder box in the file dialog closes first
            if !p.browser.escape() {
                self.picking = None;
            }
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
        // the film and animation windows lie over the others: the one opened from another first
        if self.video.publish.open {
            self.video.publish.open = false;
        } else if self.video.edit.open {
            self.video.edit.open = false;
        } else if self.anim.tl.open {
            self.anim.tl.open = false;
        } else if self.picture_ui.open {
            self.picture_ui.open = false;
        } else if self.look_win.open {
            self.look_win.open = false;
        } else if self.anim.open {
            self.anim.open = false;
        } else if self.sheet.open && self.unfold_in_front() {
            self.sheet_close();
        } else if self.section_open {
            self.close_section();
        } else if self.customize.open {
            self.customize.open = false;
            self.capturing = None;
        } else if self.settings_open {
            self.settings_open = false;
        } else if self.about_open {
            self.about_open = false;
        } else if self.sheet_open {
            self.sheet_open = false;
        } else if self.appearance_open {
            self.appearance_open = false;
        } else if self.sm.open {
            self.sm.open = false;
        } else if let Some(c) = self.catalogue.as_mut().filter(|c| c.open) {
            c.open = false;
        } else if self.bom.is_some() {
            self.bom = None;
        } else if self.overlaps.is_some() {
            self.overlaps = None;
        } else if self.sculpt.create_open {
            self.sculpt.create_open = false;
        } else if let Some(open) = self.sculpt.tool_window_open_mut() {
            *open = false;
        } else if self.stress.freq.open && self.frequency_in_front() {
            self.frequency_close();
        } else if self.mass.open {
            self.mass_close();
        } else if self.stress.stack.open {
            self.stackup_close();
        } else if self.stress.open && self.stress_in_front() {
            self.stress_close();
        } else if !self.machine_close() {
            return false;
        }
        true
    }
}
