//! The floating layout's cards (phase 7 of `docs/design-study/PHASES.md`): the Model, Properties
//! and Agent panels float as cards over a 3D view that fills the window.
//!
//! It wraps `egui_dock` rather than replacing it. The floating layout has a `DockState` of its own
//! (`App::float_dock`) whose main surface holds only the 3D view (its tab bar hidden); each card is
//! a window surface of that dock, kept inside the view (`DockArea::window_bounds`), dressed as a
//! card (the `overlay` colour at [`theme::CARD_OPACITY`], `radius::LG`, a hairline edge, the popup
//! shadow: elevation 2). A card moves and is resized as a window; its tab can be dragged into the
//! side of the view to dock it there and back out to float it again (both are `egui_dock`'s own).
//!
//! A card folds to a pill with its name (the button at the right end of its tab bar) so more of
//! the model is seen; the pill opens it again where it was. Where each card is, whether it is
//! folded and whether it is docked are kept in `gui.json` ([`Cards`], `"cards"`).

use eframe::egui::{
    self, Align, Color32, CornerRadius, Frame, Id, LayerId, Layout, Margin, Order, Pos2, Rect,
    Sense, Stroke, UiBuilder, WidgetInfo, WidgetType, pos2, vec2,
};
use egui_dock::{DockState, NodeIndex, SurfaceIndex};
use serde_json::{Value, json};

use crate::shell::Tab;
use crate::theme::{self, Tokens, radius, space, stroke};

/// The tip keys of the cards' own controls (for `tests/tips.rs`).
pub const TIP_KEYS: [&str; 2] = ["floating:Collapse card", "floating:Open card"];

/// The panels that float as cards.
pub const CARDS: [Tab; 3] = [Tab::Model, Tab::Properties, Tab::Agent];

/// The margin inside a card's frame, in points.
pub const MARGIN: f32 = space::SM;

/// The gap between a card and the edge of the view, in points.
pub const INSET: f32 = space::LG;

/// The height of a card's tab bar (the card's title), in points.
pub const BAR: f32 = 26.0;

/// The share of the view (across and up and down, from its middle) where a dragged tab floats;
/// outside it, near an edge, it docks.
pub const DOCK_EDGE: f32 = 0.6;

/// A view less high than this (points) is too small for open cards: cards that were never placed
/// by hand start folded to their pills there (and stay so until opened).
pub const SMALL_VIEW: f32 = 240.0;

/// The width a card has at first, in points.
pub const WIDTH: f32 = 260.0;

/// The room kept free at the bottom of the view for the document tabs' card (under the cards
/// and under the windows that open at the side of the view), in points, above [`INSET`].
pub const TABS_ROOM: f32 = 56.0;

/// An Agent card never placed by hand starts folded to its pill when the room it would have is
/// less high than this (points): its rows (the level, the document's level, Stop agent) would
/// not show without scrolling, and the card would cover the view for little.
pub const AGENT_LEAST: f32 = 320.0;

/// The panel's name (and the card's title).
pub fn name(tab: Tab) -> &'static str {
    match tab {
        Tab::Model => "Model",
        Tab::Properties => "Properties",
        Tab::Agent => "Agent",
        Tab::View => "View",
    }
}

/// The accessibility name of a card's fold button.
pub fn collapse_label(tab: Tab) -> String {
    format!("Collapse {} card", name(tab))
}

/// The accessibility name of a folded card's pill.
pub fn open_label(tab: Tab) -> String {
    format!("Open {} card", name(tab))
}

/// What the window keeps of one card.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Card {
    /// Where the card was (its whole frame), in points; none before it was first shown.
    pub rect: Option<Rect>,
    /// Folded to its pill.
    pub collapsed: bool,
    /// Docked into the side of the view instead of floating.
    pub docked: bool,
}

/// What the window keeps of the three cards.
#[derive(Debug, Clone, Copy, Default)]
pub struct Cards {
    pub model: Card,
    pub properties: Card,
    pub agent: Card,
    /// Where the open floating cards were drawn in the last frame (in the order of [`CARDS`]),
    /// whether placed by hand or not: the windows that open at the side of the view keep clear
    /// of them (`dialogplace`). Not kept in the settings file, and not part of what is compared.
    pub on_screen: [Option<Rect>; 3],
    /// The cards the pointer was pressed on and is still held on (moved or resized by hand): on
    /// release their place is the one kept. Not kept, not compared.
    pub held: [bool; 3],
    /// Where the pills of the folded cards were drawn in the last frame (in the order of
    /// [`CARDS`]): a window at the side of the view and a frame of the model keep clear of them
    /// too (real-window run 5: at 1280x720 the Stress check opened over the folded Agent's pill).
    /// Not kept, not compared.
    pub pills_on_screen: [Option<Rect>; 3],
}

impl PartialEq for Cards {
    fn eq(&self, o: &Self) -> bool {
        self.model == o.model && self.properties == o.properties && self.agent == o.agent
    }
}

impl Cards {
    pub fn get(&self, tab: Tab) -> Card {
        match tab {
            Tab::Properties => self.properties,
            Tab::Agent => self.agent,
            _ => self.model,
        }
    }

    pub fn get_mut(&mut self, tab: Tab) -> &mut Card {
        match tab {
            Tab::Properties => &mut self.properties,
            Tab::Agent => &mut self.agent,
            _ => &mut self.model,
        }
    }

    /// As the settings file keeps them.
    pub fn to_json(&self) -> Value {
        Value::Object(
            CARDS
                .iter()
                .map(|t| {
                    let c = self.get(*t);
                    (
                        name(*t).to_owned(),
                        json!({
                            "rect": c.rect.map(|r| [r.min.x, r.min.y, r.width(), r.height()]),
                            "collapsed": c.collapsed,
                            "docked": c.docked,
                        }),
                    )
                })
                .collect(),
        )
    }

    /// What the data says; what is missing or of the wrong kind stays as it is. A rectangle must
    /// be finite and at least a title high.
    pub fn load_from(&mut self, v: &Value) {
        for t in CARDS {
            let Some(c) = v.get(name(t)) else { continue };
            let card = self.get_mut(t);
            if let Some(r) = c.get("rect").and_then(Value::as_array)
                && r.len() == 4
            {
                let n: Vec<f32> = r
                    .iter()
                    .filter_map(Value::as_f64)
                    .map(|x| x as f32)
                    .collect();
                if n.len() == 4 && n.iter().all(|x| x.is_finite()) && n[2] >= 40.0 && n[3] >= 20.0 {
                    card.rect = Some(Rect::from_min_size(pos2(n[0], n[1]), vec2(n[2], n[3])));
                }
            }
            if let Some(b) = c.get("collapsed").and_then(Value::as_bool) {
                card.collapsed = b;
            }
            if let Some(b) = c.get("docked").and_then(Value::as_bool) {
                card.docked = b;
            }
        }
    }
}

/// Where a card is at first: the Model at the left, the Properties and the Agent at the right
/// (the Properties over the Agent when both are there), inside the view.
pub fn default_rect(tab: Tab, view: Rect) -> Rect {
    let w = WIDTH.min((view.width() - 3.0 * INSET) / 2.0).max(120.0);
    let top = view.top() + INSET;
    let bottom = view.bottom() - INSET - TABS_ROOM;
    let h = (bottom - top).max(BAR * 3.0);
    match tab {
        Tab::Properties => Rect::from_min_size(
            pos2(view.right() - INSET - w, top),
            vec2(w, (h * 0.45).max(BAR * 3.0)),
        ),
        Tab::Agent => {
            let y = top + h * 0.45 + INSET;
            Rect::from_min_max(
                pos2(view.right() - INSET - w, y),
                pos2(view.right() - INSET, bottom.max(y + BAR * 3.0)),
            )
        }
        _ => Rect::from_min_size(pos2(view.left() + INSET, top), vec2(w, h)),
    }
}

/// The part of the view the cards are kept in: the view under a band at its top (`band` points
/// high) that something over the view needs to keep in sight. The band never takes more than a
/// third of the view.
pub fn card_room(view: Rect, band: f32) -> Rect {
    let band = band.clamp(0.0, view.height() / 3.0);
    Rect::from_min_max(pos2(view.left(), view.top() + band), view.max)
}

/// How high the band at the top of the view is that the cards keep free: in a sketch, the strip
/// over the canvas (the edit tool's numbers on one row, the sides of a polygon and how far the
/// sketch is solved, "N degrees of freedom", on the next); over the 3D view, a bar drawn above
/// the picture (the Sculpt brush settings: the picture starts lower). `spacing` is the style's.
pub fn top_band(shell: &crate::shell::Shell, spacing: &egui::style::Spacing, view: Rect) -> f32 {
    let row = spacing.interact_size.y + spacing.item_spacing.y;
    if let Some(e) = shell.sketch.as_ref().filter(|e| e.doc == shell.active) {
        let rows = if e.tool.is_edit() { 2.0 } else { 1.0 };
        return rows * row + space::SM;
    }
    // (only the Sculpt brush bar is drawn above the picture: a view's rectangle from another
    // layout, still remembered in the first frame after a switch, is no band)
    if shell.drawing_in_front() || shell.cam_in_front() || !shell.sculpt_bar_shown(shell.active) {
        return 0.0;
    }
    // (the bar as it was drawn last, when it was drawn in this layout at the top of this view:
    // one drawn in the classic layout's panel, in the first frames after a switch, is no band;
    // taller there, it folded cards that had room)
    match shell.sculpt.bar_rect {
        Some(b)
            if shell.sculpt.bar_layout == Some(crate::theme::Layout::Floating)
                && (b.left() - view.left()).abs() < 24.0
                && (b.top() - view.top()).abs() < 24.0 =>
        {
            b.bottom() - view.top() + space::SM
        }
        _ => 0.0,
    }
}

/// Whether a card never placed by hand starts folded to its pill in this room: every card in a
/// view too small for open cards ([`SMALL_VIEW`]), the Agent card also when its place is less
/// high than [`AGENT_LEAST`].
pub fn starts_folded(tab: Tab, room: Rect) -> bool {
    room.height() < SMALL_VIEW
        || (tab == Tab::Agent && default_rect(tab, room).height() < AGENT_LEAST)
}

/// A rectangle moved (and if need be shrunk) to lie inside `bounds`.
pub fn keep_inside(r: Rect, bounds: Rect) -> Rect {
    let size = vec2(
        r.width().min(bounds.width()),
        r.height().min(bounds.height()),
    );
    let min = pos2(
        r.min
            .x
            .clamp(bounds.min.x, (bounds.max.x - size.x).max(bounds.min.x)),
        r.min
            .y
            .clamp(bounds.min.y, (bounds.max.y - size.y).max(bounds.min.y)),
    );
    Rect::from_min_size(min, size)
}

/// The egui id of the window `egui_dock` makes for a window surface (its `show_window_surface`).
pub fn window_id(s: SurfaceIndex) -> Id {
    Id::new(format!("window {s:?}"))
}

/// Put a card into the floating dock: docked into the side of the view when it was docked, else
/// as a window where it was (or where it goes at first), inside the view.
pub fn add_card(dock: &mut DockState<Tab>, tab: Tab, cards: &Cards, view: Rect) {
    let card = cards.get(tab);
    if card.docked {
        let main = dock.main_surface_mut();
        if tab == Tab::Model {
            let _ = main.split_left(NodeIndex::root(), 0.2, vec![tab]);
        } else {
            let _ = main.split_right(NodeIndex::root(), 0.78, vec![tab]);
        }
        return;
    }
    let r = keep_inside(card.rect.unwrap_or_else(|| default_rect(tab, view)), view);
    let s = dock.add_window(vec![tab]);
    if let Some(w) = dock.get_window_state_mut(s) {
        // (egui_dock's size is the window's whole size: held by `tests/floating_layout.rs`)
        w.set_position(r.min).set_size(r.size());
    }
}

/// The floating dock: the 3D view alone on the main surface (no tab bar), and the cards that are
/// wanted and not folded.
pub fn build(cards: &Cards, view: Rect, wanted: &[Tab]) -> DockState<Tab> {
    let mut dock = DockState::new(vec![Tab::View]);
    hide_view_bar(&mut dock);
    for t in CARDS {
        if wanted.contains(&t) && !cards.get(t).collapsed {
            add_card(&mut dock, t, cards, view);
        }
    }
    dock
}

/// The 3D view's leaf has no tab bar (there is nothing to choose), and it holds the view alone: a
/// card dropped into its middle is put beside it instead (it could not be dragged out again).
pub fn hide_view_bar(dock: &mut DockState<Tab>) {
    let mut extra = Vec::new();
    for node in dock.main_surface_mut().iter_mut() {
        if let Some(leaf) = node.get_leaf_mut()
            && leaf.tabs.contains(&Tab::View)
        {
            leaf.tab_bar_hidden = true;
            if leaf.tabs.len() > 1 {
                extra.extend(leaf.tabs.iter().copied().filter(|t| *t != Tab::View));
                leaf.tabs.retain(|t| *t == Tab::View);
                let _ = leaf.set_active_tab(0);
            }
        }
    }
    for t in extra {
        let main = dock.main_surface_mut();
        let view = main
            .find_tab(&Tab::View)
            .map_or(NodeIndex::root(), |(n, _)| n);
        if t == Tab::Model {
            let _ = main.split_left(view, 0.2, vec![t]);
        } else {
            let _ = main.split_right(view, 0.78, vec![t]);
        }
    }
}

/// The card frame and the dock's look for the floating layout: the cards are windows of
/// `egui_dock`, framed by `Frame::window` of the style they are shown in.
pub fn card_styles(base: &egui::Style, t: &Tokens) -> (egui::Style, egui_dock::Style) {
    let mut s = base.clone();
    let card = t.overlay.gamma_multiply(theme::CARD_OPACITY);
    s.visuals.window_fill = card;
    s.visuals.window_corner_radius = CornerRadius::same(radius::LG as u8);
    // (the same ground, edge and shadow as `card_frame`)
    s.visuals.window_stroke = Stroke::new(stroke::HAIRLINE, t.border);
    s.visuals.window_shadow = s.visuals.popup_shadow;
    s.spacing.window_margin = Margin::same(MARGIN as i8);
    let mut dock = crate::app::dock_style(&s, t);
    let flat = |ink: Color32| egui_dock::TabInteractionStyle {
        outline_color: Color32::TRANSPARENT,
        corner_radius: CornerRadius::ZERO,
        bg_fill: Color32::TRANSPARENT,
        text_color: ink,
    };
    // the tab bar and the body show the card's own ground
    dock.tab_bar.bg_fill = Color32::TRANSPARENT;
    dock.tab_bar.height = BAR;
    dock.tab.active = flat(t.text_strong);
    dock.tab.focused = flat(t.text_strong);
    dock.tab.active_with_kb_focus = flat(t.text_strong);
    dock.tab.focused_with_kb_focus = flat(t.text_strong);
    dock.tab.inactive = flat(t.text);
    dock.tab.inactive_with_kb_focus = flat(t.text);
    dock.tab.hovered = egui_dock::TabInteractionStyle {
        bg_fill: t.hover,
        ..flat(t.text_strong)
    };
    dock.tab.tab_body.bg_fill = Color32::TRANSPARENT;
    // a tab dragged over the view shows where it lands: near an edge it docks there, anywhere
    // else in the view it floats as a card (never into the view's own leaf: it has no tab bar)
    dock.overlay.overlay_type = egui_dock::OverlayType::HighlightedAreas;
    dock.overlay.feel.center_drop_coverage = 0.0;
    dock.overlay.feel.window_drop_coverage = DOCK_EDGE;
    dock.overlay.selection_color = t.accent_soft;
    // the view's hidden tab bar has no button to show it (there is nothing to choose)
    dock.buttons.show_tab_bar_size = 0.0;
    dock.buttons.show_tab_bar_color = Color32::TRANSPARENT;
    dock.buttons.show_tab_bar_active_color = Color32::TRANSPARENT;
    (s, dock)
}

/// The tabs of every window surface of the dock, with the surface.
pub fn windows(dock: &DockState<Tab>) -> Vec<(SurfaceIndex, Vec<Tab>)> {
    let mut out: Vec<(SurfaceIndex, Vec<Tab>)> = Vec::new();
    for (path, tab) in dock.iter_all_tabs() {
        if path.surface.is_main() {
            continue;
        }
        match out.iter_mut().find(|(s, _)| *s == path.surface) {
            Some((_, v)) => v.push(*tab),
            None => out.push((path.surface, vec![*tab])),
        }
    }
    out
}

/// Read back where the cards are and whether they are docked. A card's place is kept from the
/// moment the pointer is pressed on it (it may be moved or resized); until then it has none and
/// goes where cards go at first (`follow_view`). The place kept is the one the person gave it:
/// where it was when the pointer let go of it, or where it was dropped when it was floated out
/// of the side of the view. Where the window shows it for a while (pushed down under a sketch's
/// strip, shrunk into a smaller window) is not kept: it goes back when there is room
/// (`keep_cards_inside`). A card floated out of the side of the view gets the size it had as a
/// card (or [`WIDTH`] across), not the size of the side it was docked in.
pub fn read_back(ctx: &egui::Context, dock: &mut DockState<Tab>, cards: &mut Cards) {
    let down = ctx.input(|i| i.pointer.any_down());
    let origin = ctx.input(|i| i.pointer.press_origin());
    let mut resize: Vec<(SurfaceIndex, Rect)> = Vec::new();
    for (path, tab) in dock.iter_all_tabs() {
        if *tab == Tab::View {
            continue;
        }
        let i = CARDS.iter().position(|t| t == tab).unwrap_or(0);
        let held = &mut cards.held[i];
        let card = match *tab {
            Tab::Properties => &mut cards.properties,
            Tab::Agent => &mut cards.agent,
            _ => &mut cards.model,
        };
        let was_docked = card.docked;
        if !down {
            card.docked = path.surface.is_main();
        }
        if path.surface.is_main() {
            *held = false;
            continue;
        }
        let Some(r) = ctx.memory(|m| m.area_rect(window_id(path.surface))) else {
            continue;
        };
        if !r.is_positive() {
            continue;
        }
        let r = Rect::from_min_max(r.min.round(), r.max.round());
        if down {
            if origin.is_some_and(|p| r.contains(p)) {
                *held = true;
                if card.rect.is_none() {
                    card.rect = Some(r);
                }
            }
        } else if was_docked {
            // floated out of the side of the view: where it was dropped, at its card size
            let size = card.rect.map_or(vec2(WIDTH, r.height()), |k| k.size());
            let to = Rect::from_min_size(r.min, size);
            card.rect = Some(to);
            resize.push((path.surface, to));
            *held = false;
        } else if *held {
            card.rect = Some(r);
            *held = false;
        }
    }
    for (s, to) in resize {
        if let Some(w) = dock.get_window_state_mut(s) {
            w.set_position(to.min).set_size(to.size());
        }
    }
}

/// Note where the open floating cards are now (`Cards::on_screen`); docked and folded ones have
/// no place over the view.
pub fn note_on_screen(ctx: &egui::Context, dock: &DockState<Tab>, cards: &mut Cards) {
    let mut seen = [None; 3];
    for (s, tabs) in windows(dock) {
        let Some(r) = ctx.memory(|m| m.area_rect(window_id(s))) else {
            continue;
        };
        for tab in tabs {
            if let Some(i) = CARDS.iter().position(|t| *t == tab) {
                seen[i] = Some(r);
            }
        }
    }
    cards.on_screen = seen;
}

/// A folded card opened from its pill: open, and where it would fold again at once (it was
/// folded because the room is small and was never placed by hand) given the place it opens at,
/// so that it stays open as the person asked.
pub fn open_from_pill(cards: &mut Cards, tab: Tab, room: Rect) {
    let card = cards.get_mut(tab);
    card.collapsed = false;
    if card.rect.is_none() && starts_folded(tab, room) {
        card.rect = Some(keep_inside(default_rect(tab, room), room));
    }
}

/// The places of the open floating cards over the view (for `dialogplace`).
pub fn shown_rects(cards: &Cards) -> Vec<Rect> {
    cards.on_screen.iter().flatten().copied().collect()
}

/// The places of everything of the cards over the view: the open cards and the pills of the
/// folded ones (for the room of the windows at the side of the view and of a frame of the model).
pub fn over_view_rects(cards: &Cards) -> Vec<Rect> {
    cards
        .on_screen
        .iter()
        .chain(cards.pills_on_screen.iter())
        .flatten()
        .copied()
        .collect()
}

/// Note where the pills of the folded cards (`shown`) were drawn this frame.
pub fn note_pills(ctx: &egui::Context, shown: &[Tab], cards: &mut Cards) {
    cards.pills_on_screen = CARDS.map(|tab| {
        shown
            .contains(&tab)
            .then(|| ctx.memory(|m| m.area_rect(Id::new(("card-pill", name(tab))))))
            .flatten()
    });
}

/// The least height a column at the side of the view keeps when it moves under or over a card
/// ([`column_clear_of`]): its heading and a few rows. Less than that, it moves beside the card.
pub const COLUMN_LEAST: f32 = 160.0;

/// Where a column at the side of the view goes (a list beside a canvas: the Constraints of a
/// sketch, at the right) so that no open card (`cards`) lies on it: `col` is where it would be.
/// The tallest part of it that the cards leave free, when that is at least `least` high; else
/// the whole height, moved to the left of the cards on it (in the left half of `view`: to
/// their right).
pub fn column_clear_of(col: Rect, view: Rect, cards: &[Rect], least: f32) -> Rect {
    let gap = space::SM;
    let on: Vec<Rect> = cards
        .iter()
        .copied()
        .filter(|c| c.is_positive() && c.intersects(col))
        .collect();
    if on.is_empty() {
        return col;
    }
    // the free stretches of the column's height, between the cards on it
    let mut spans: Vec<(f32, f32)> = on
        .iter()
        .map(|c| (c.top() - gap, c.bottom() + gap))
        .collect();
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut best = (col.top(), col.top());
    let mut y = col.top();
    for (a, b) in spans.iter().copied().chain([(col.bottom(), col.bottom())]) {
        if a.min(col.bottom()) - y > best.1 - best.0 {
            best = (y, a.min(col.bottom()));
        }
        y = y.max(b);
    }
    if best.1 - best.0 >= least {
        return Rect::from_x_y_ranges(col.x_range(), best.0..=best.1);
    }
    let w = col.width();
    if col.center().x < view.center().x {
        let left = on.iter().map(|c| c.right()).fold(col.left(), f32::max) + gap;
        Rect::from_min_size(pos2(left, col.top()), vec2(w, col.height()))
    } else {
        let right = on.iter().map(|c| c.left()).fold(col.right(), f32::min) - gap;
        Rect::from_min_size(pos2(right - w, col.top()), vec2(w, col.height()))
    }
}

impl crate::shell::Shell {
    /// [`column_clear_of`] the open floating cards, in the floating layout; `col` as it is in the
    /// classic one.
    pub fn column_clear_of_cards(&self, col: Rect) -> Rect {
        if self.layout != theme::Layout::Floating {
            return col;
        }
        column_clear_of(col, self.central, &shown_rects(&self.cards), COLUMN_LEAST)
    }
}

/// The frame of everything that floats over the view as a card (the document tabs, the band of
/// the ribbon's groups, a folded card's pill): the `overlay` colour at [`theme::CARD_OPACITY`], a
/// hairline `border`, the popup shadow (elevation 2) and `radius`: [`radius::LG`] for a card,
/// [`PILL_RADIUS`] for a pill. The cards themselves are framed the same way by `card_styles`.
pub fn card_frame(t: &Tokens, visuals: &egui::Visuals, round: f32) -> Frame {
    Frame::new()
        .fill(t.overlay.gamma_multiply(theme::CARD_OPACITY))
        .stroke(Stroke::new(stroke::HAIRLINE, t.border))
        .corner_radius(CornerRadius::same(round as u8))
        .shadow(visuals.popup_shadow)
}

/// How far a ribbon group's card in the floating layout reaches above the group, in points.
pub const TRAY_PAD: f32 = space::XS;

/// How far a ribbon group's card reaches below the group, in points: the caption at the bottom
/// of the group gets room under it, more than [`TRAY_PAD`] (the buttons at the top have their own
/// frames; the caption's text alone sat almost on the card's edge). The floating bar adds the
/// difference under the groups, so the card stays inside the ribbon.
pub const CARD_BOTTOM_PAD: f32 = space::SM + space::XS;

/// The least room between a group's caption and the left and right edges of its card, beyond
/// [`CARD_SIDE_PAD`]: on cards a group is at least as wide as its caption and this at each side
/// (`ribbon::caption_span`), so a card as narrow as its caption keeps its text off the edges.
pub const CAPTION_SIDE_ROOM: f32 = space::SM;

/// How far a ribbon group's card reaches past the group at its left and right, in points. The
/// gap after a group (`ribbon::GROUP_GAP`, 12 points) less this on both sides leaves 4 points
/// between two cards, more when the window is wider than the groups need.
pub const CARD_SIDE_PAD: f32 = space::SM;

/// The card round one ribbon group (`ribbon::group_rects`): the group's buttons and caption with
/// [`CARD_SIDE_PAD`] at the sides, [`TRAY_PAD`] above and [`CARD_BOTTOM_PAD`] below.
pub fn group_card_rect(group: Rect) -> Rect {
    Rect::from_min_max(
        group.min - vec2(CARD_SIDE_PAD, TRAY_PAD),
        group.max + vec2(CARD_SIDE_PAD, CARD_BOTTOM_PAD),
    )
}

/// The cards under the floating layout's ribbon groups (the C design: one card per group, the
/// groups themselves are the ribbon's, in the same places as in the classic ribbon): each the
/// `raised` ground part way to the `surface` (opaque, so the text on it is measured on what is
/// painted), a hairline `border`, [`radius::LG`].
pub fn tray_shape(t: &Tokens, groups: &[Rect]) -> egui::Shape {
    egui::Shape::Vec(
        groups
            .iter()
            .map(|g| {
                egui::Shape::Rect(egui::epaint::RectShape::new(
                    group_card_rect(*g),
                    CornerRadius::same(radius::LG as u8),
                    theme::mix(t.raised, 0.55, t.surface),
                    Stroke::new(stroke::HAIRLINE, t.border),
                    egui::StrokeKind::Inside,
                ))
            })
            .collect(),
    )
}

/// The corner radius of a folded card's pill: round ends at a title's height ([`BAR`]).
pub const PILL_RADIUS: f32 = radius::XL;

/// A card that no longer fits the view (the window was made smaller, a sketch's strip takes the
/// top of the view, or the card was placed before the view was known) is moved and shrunk into
/// it; a card placed by hand goes back to its place (or as near as the view lets it) when there
/// is room again. Cards held by the pointer, and cards being floated out of the side of the
/// view, are left to `read_back`.
pub fn keep_cards_inside(
    ctx: &egui::Context,
    dock: &mut DockState<Tab>,
    view: Rect,
    cards: &Cards,
) {
    if ctx.input(|i| i.pointer.any_down()) || !view.is_positive() {
        return;
    }
    for (s, tabs) in windows(dock) {
        let Some(r) = ctx.memory(|m| m.area_rect(window_id(s))) else {
            continue;
        };
        let i = CARDS.iter().position(|t| *t == tabs[0]);
        if i.is_some_and(|i| cards.held[i]) || cards.get(tabs[0]).docked {
            continue;
        }
        let to = match cards.get(tabs[0]).rect {
            Some(wish) => {
                let to = keep_inside(wish, view);
                let moved = (to.min - r.min).length() > 1.0;
                let grows = to.width() > r.width() + 1.0 || to.height() > r.height() + 1.0;
                (moved || grows || !view.expand(1.0).contains_rect(r)).then_some(to)
            }
            None => (!view.expand(1.0).contains_rect(r)).then(|| keep_inside(r, view)),
        };
        if let Some(to) = to
            && let Some(w) = dock.get_window_state_mut(s)
        {
            w.set_position(to.min).set_size(to.size());
        }
    }
}

/// Cards that were never moved (they have no place kept) go where cards go at first in the
/// view, again whenever the view changes (the ribbon settles in the first frames, the window is
/// resized). A card that was moved or resized stays (`keep_cards_inside` keeps it inside).
pub fn follow_view(
    dock: &mut DockState<Tab>,
    cards: &Cards,
    placed_for: &mut Option<Rect>,
    view: Rect,
) {
    if *placed_for == Some(view) || !view.is_positive() {
        return;
    }
    *placed_for = Some(view);
    for (s, tabs) in windows(dock) {
        let tab = tabs[0];
        if cards.get(tab).rect.is_none() {
            let to = default_rect(tab, view);
            if let Some(w) = dock.get_window_state_mut(s) {
                w.set_position(to.min).set_size(to.size());
            }
        }
    }
}

/// In a view too small for open cards ([`SMALL_VIEW`]), the cards never placed by hand fold to
/// their pills (the fold is kept, as one made by hand); so does the Agent card where its place
/// would be too low for its rows ([`starts_folded`]). Returns the folded tabs.
pub fn fold_in_small_view(dock: &mut DockState<Tab>, cards: &mut Cards, view: Rect) -> Vec<Tab> {
    let mut out = Vec::new();
    if !view.is_positive() {
        return out;
    }
    for (_, tabs) in windows(dock) {
        for tab in tabs {
            if cards.get(tab).rect.is_none() && starts_folded(tab, view) {
                if let Some(found) = dock.find_tab(&tab) {
                    dock.remove_tab(found);
                }
                cards.get_mut(tab).collapsed = true;
                out.push(tab);
            }
        }
    }
    out
}

/// The fold button at the right end of each card's tab bar, on the card's own layer. Returns the
/// tabs of the card whose button was pressed.
pub fn collapse_buttons(ctx: &egui::Context, dock: &DockState<Tab>) -> Option<Vec<Tab>> {
    let t = theme::tokens(ctx);
    let mut pressed = None;
    for (s, tabs) in windows(dock) {
        let Some(r) = ctx.memory(|m| m.area_rect(window_id(s))) else {
            continue;
        };
        let side = BAR - 6.0;
        let at = Rect::from_min_size(
            pos2(
                r.right() - MARGIN - stroke::HAIRLINE - side - 2.0,
                r.top() + MARGIN + stroke::HAIRLINE + 3.0,
            ),
            vec2(side, side),
        );
        let layer = LayerId::new(Order::Middle, window_id(s));
        let mut ui = egui::Ui::new(
            ctx.clone(),
            Id::new(("card-collapse", s)),
            UiBuilder::new().layer_id(layer).max_rect(at),
        );
        ui.set_clip_rect(at.expand(1.0));
        let resp = ui.allocate_rect(at, Sense::click());
        let label = collapse_label(tabs[0]);
        resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, &label));
        if resp.hovered() {
            ui.painter().rect_filled(at, radius::SM, t.hover);
        }
        // a short line: fold down to the title
        let ink = if resp.hovered() {
            t.text_strong
        } else {
            t.text_muted
        };
        let y = at.center().y.round() + 0.5;
        ui.painter().line_segment(
            [pos2(at.left() + 5.0, y), pos2(at.right() - 5.0, y)],
            Stroke::new(1.5, ink),
        );
        let resp = crate::tips::on(resp, TIP_KEYS[0], &label, None);
        if resp.clicked() {
            pressed = Some(tabs);
        }
    }
    pressed
}

/// The pills of the folded cards, at the top-left corner each card had, inside the view. Returns
/// the card whose pill was pressed.
pub fn pills(ctx: &egui::Context, cards: &Cards, view: Rect, shown: &[Tab]) -> Option<Tab> {
    let t = theme::tokens(ctx);
    let mut pressed = None;
    let mut taken: Vec<Rect> = Vec::new();
    for tab in shown.iter().copied() {
        let card = cards.get(tab);
        let mut at: Pos2 = card.rect.unwrap_or_else(|| default_rect(tab, view)).min;
        // two pills never lie on each other
        while taken.iter().any(|r| r.contains(at + vec2(4.0, 4.0))) {
            at.y += BAR + space::SM;
        }
        let at = keep_inside(Rect::from_min_size(at, vec2(110.0, BAR)), view).min;
        let shown_area = egui::Area::new(Id::new(("card-pill", name(tab))))
            .order(Order::Middle)
            .fixed_pos(at)
            .constrain_to(view)
            .show(ctx, |ui| {
                card_frame(&t, ui.visuals(), PILL_RADIUS)
                    .inner_margin(Margin::symmetric(space::SM as i8, space::XS as i8))
                    .show(ui, |ui| {
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            let r = ui.add(egui::Button::new(name(tab)).frame(false));
                            let label = open_label(tab);
                            r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, &label));
                            crate::tips::on(r, TIP_KEYS[1], &label, None).clicked()
                        })
                        .inner
                    })
                    .inner
            });
        taken.push(shown_area.response.rect);
        if shown_area.inner {
            pressed = Some(tab);
        }
    }
    pressed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cards_read_back_from_the_settings_file() {
        let mut c = Cards::default();
        c.model.rect = Some(Rect::from_min_size(pos2(12.0, 140.0), vec2(250.0, 400.0)));
        c.properties.collapsed = true;
        c.agent.docked = true;
        let mut back = Cards::default();
        back.load_from(&c.to_json());
        assert_eq!(back, c);
        // nonsense is left out
        let mut d = Cards::default();
        d.load_from(&json!({"Model": {"rect": [1, 2, 3], "collapsed": "yes"}, "View": {}}));
        assert_eq!(d, Cards::default());
        d.load_from(&json!({"Model": {"rect": [0, 0, 5, 5]}}));
        assert_eq!(
            d.model.rect, None,
            "a card smaller than its title is not taken"
        );
    }

    #[test]
    fn a_column_at_the_side_keeps_clear_of_the_cards() {
        let col = Rect::from_min_size(pos2(1300.0, 160.0), vec2(250.0, 700.0));
        let view = Rect::from_min_size(pos2(0.0, 150.0), vec2(1590.0, 720.0));
        assert_eq!(column_clear_of(col, view, &[], COLUMN_LEAST), col);
        // a card at the top right: the column goes under it
        let top = Rect::from_min_size(pos2(1320.0, 180.0), vec2(260.0, 280.0));
        let r = column_clear_of(col, view, &[top], COLUMN_LEAST);
        assert!(!r.intersects(top) && r.top() > top.bottom() && r.x_range() == col.x_range());
        assert!((r.bottom() - col.bottom()).abs() < 0.1, "{r:?}");
        // a card over the whole height (and one under it): beside them, as wide as it was
        let low = Rect::from_min_size(pos2(1320.0, 470.0), vec2(260.0, 380.0));
        let r = column_clear_of(col, view, &[top, low], COLUMN_LEAST);
        assert!(!r.intersects(top) && !r.intersects(low), "{r:?}");
        assert!(r.right() < top.left() && (r.width() - col.width()).abs() < 0.1);
        assert_eq!(r.y_range(), col.y_range());
        // a card not on the column changes nothing
        let left = Rect::from_min_size(pos2(12.0, 180.0), vec2(260.0, 500.0));
        assert_eq!(column_clear_of(col, view, &[left], COLUMN_LEAST), col);
    }

    #[test]
    fn a_card_is_kept_inside_the_view() {
        let view = Rect::from_min_size(pos2(0.0, 100.0), vec2(800.0, 500.0));
        let r = keep_inside(
            Rect::from_min_size(pos2(700.0, 50.0), vec2(300.0, 900.0)),
            view,
        );
        assert!(view.contains_rect(r), "{r:?}");
        for t in CARDS {
            let d = default_rect(t, view);
            assert!(view.contains_rect(d), "{t:?} {d:?}");
        }
        assert!(
            default_rect(Tab::Model, view).right() < default_rect(Tab::Properties, view).left()
        );
        assert!(
            default_rect(Tab::Properties, view).bottom() < default_rect(Tab::Agent, view).top()
        );
    }
}
