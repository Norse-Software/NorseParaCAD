//! The radial quick menu: press the right mouse button on a body, a face, an edge or a sketch
//! object, drag in a direction and let go, and the command in that direction runs. A short quick
//! stroke runs it without the menu being drawn; a slower one (or one held still for a moment)
//! shows the menu round the place where the button went down. Letting go inside the small circle
//! in the middle, or pressing Esc, does nothing.
//!
//! Nothing here is a command of its own. Each sector stands for a button that already exists
//! (the ribbon's, the Sketch tab's, an entry of the list menu) and runs through the very same
//! code, with the same rules for when it is grey. What is in which sector is ONE table, `TABLE`
//! below; edit that table (see `docs/QUICKMENU.md`) and nothing else.
//!
//! The mouse: a right press that is let go without moving is a click and opens the list menu as
//! before; a right drag that starts on nothing, and the middle button, move the view as before.
//! The switch "Radial quick menu" in Settings turns the whole thing off (a right drag then moves
//! the view on a figure too).

use std::f32::consts::TAU;

use eframe::egui::{
    self, Align2, FontId, Id, Order, PointerButton, Pos2, Rect, Sense, Shape, Stroke, Vec2,
    WidgetInfo, WidgetType, pos2, vec2,
};
use sf_viewport::Element;

use crate::shell::Shell;
use crate::sketchui::SketchEdit;

/// Inside this many points of where the button went down nothing is chosen.
pub const DEAD_ZONE: f32 = 24.0;
/// The outer radius of the drawn menu, in points.
pub const RADIUS: f32 = 140.0;
/// Where the words of a sector are, from the middle.
const LABEL_RADIUS: f32 = 90.0;
/// The menu is drawn once the button has been held this long (seconds). A stroke that is let go
/// before that, outside the dead zone, runs its command and the menu is never shown.
pub const SHOW_AFTER: f64 = 0.15;
/// How many sectors a menu has.
pub const SECTORS: usize = 8;
/// The key that brings the ring up while it is held, when the setting says so.
pub const KEY: egui::Key = egui::Key::Space;

/// What brings the ring up (the setting "Open the radial menu with"). In every way a right drag
/// that starts on a figure opens it; the other two add one more way.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Opening {
    /// A right drag that starts on a figure (or anywhere with Ctrl).
    #[default]
    Drag,
    /// That, and holding the right button still for a moment anywhere: on nothing the ring of
    /// empty space (of the open sketch in the sketch) comes.
    Hold,
    /// That, and holding the Space key over the view: the ring comes at once round the pointer,
    /// moving the pointer picks the sector, letting go of the key (or a left click) runs it.
    Key,
}

impl Opening {
    pub const ALL: [Opening; 3] = [Opening::Drag, Opening::Hold, Opening::Key];

    /// The words in Settings.
    pub fn label(self) -> &'static str {
        match self {
            Opening::Drag => "Right drag on a figure",
            Opening::Hold => "Right drag, or hold the right button",
            Opening::Key => "Right drag, or hold Space",
        }
    }

    /// The word in the settings file.
    pub fn key(self) -> &'static str {
        match self {
            Opening::Drag => "drag",
            Opening::Hold => "hold",
            Opening::Key => "key",
        }
    }

    pub fn from_key(k: &str) -> Option<Opening> {
        Opening::ALL.into_iter().find(|o| o.key() == k)
    }
}

/// What is under the pointer when the button goes down: which set of commands the menu holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Context {
    /// A sketch is open (the set a Ctrl + right drag brings up in the sketch).
    Sketch,
    /// A line, circle, arc or point of the open sketch.
    SketchEntity,
    Face,
    Edge,
    Body,
    /// Nothing (the set a Ctrl + right drag brings up in the 3D view).
    Empty,
    /// A component of an assembly (a placed part).
    Component,
}

impl Context {
    pub const ALL: [Context; 7] = [
        Context::Sketch,
        Context::SketchEntity,
        Context::Face,
        Context::Edge,
        Context::Body,
        Context::Empty,
        Context::Component,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Context::Sketch => "Open sketch",
            Context::SketchEntity => "Sketch object",
            Context::Face => "Face",
            Context::Edge => "Edge",
            Context::Body => "Body",
            Context::Empty => "Empty space",
            Context::Component => "Component",
        }
    }
}

/// What a sector does when it is chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    /// The button of this name in the ribbon or the quick bar (`Shell::run_command`).
    Ribbon(&'static str),
    /// The button of this name in the Sketch tab (`Shell::sketch_press`).
    Sketch(&'static str),
    /// Run the command that was given last once more.
    Repeat,
    /// "Hide selected" of the list menu.
    HideSelected,
    /// Show everything that is hidden; when nothing is hidden, hide what is selected.
    ShowHide,
    /// "Select tangent edges" of the list menu.
    SelectChain,
    /// Does not exist yet; the words say what is missing.
    Later(&'static str),
    /// Hide every body but the selected ones; given again, show them all (`contextmenu.rs`).
    Isolate,
    /// Show everything that is hidden.
    ShowAll,
    /// Select nothing.
    ClearSelection,
    /// Suppress the selected component, or take the suppression off.
    ComponentSuppress,
    /// Take the selected component out of the assembly.
    ComponentRemove,
    /// Open the part file of the selected component in a tab of its own.
    OpenPart,
    /// Something done to the feature that made the selected face (asked of the session first).
    Owner(crate::contextmenu::Owner),
    /// Hide the selected component in the assembly's file, or show it again (`compvis.rs`).
    ComponentHide,
    /// Isolate the selected component in the assembly's file; given again, end it.
    ComponentIsolateSaved,
    /// Make the selected component see-through, or solid again.
    ComponentSeeThrough,
    /// Show every component of the assembly again.
    ComponentShowAll,
}

/// One sector: the words on it, and what it does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slot {
    pub label: &'static str,
    pub act: Act,
}

type Row = [Option<Slot>; SECTORS];

const fn slot(label: &'static str, act: Act) -> Option<Slot> {
    Some(Slot { label, act })
}
/// A sector with the name of a ribbon button.
const fn rb(label: &'static str) -> Option<Slot> {
    slot(label, Act::Ribbon(label))
}
/// A sector whose words differ from the name of the ribbon button.
const fn rb_as(label: &'static str, button: &'static str) -> Option<Slot> {
    slot(label, Act::Ribbon(button))
}
/// A sector with the name of a Sketch tab button.
const fn sk(label: &'static str) -> Option<Slot> {
    slot(label, Act::Sketch(label))
}
const fn sk_as(label: &'static str, button: &'static str) -> Option<Slot> {
    slot(label, Act::Sketch(button))
}
const fn later(label: &'static str, what: &'static str) -> Option<Slot> {
    slot(label, Act::Later(what))
}

/// THE table: for each context, the eight sectors, clockwise from straight up (up, up and right,
/// right, down and right, down, down and left, left, up and left). `None` is an empty sector.
pub const TABLE: [(Context, Row); 7] = [
    (
        Context::Sketch,
        [
            sk("Finish Sketch"),
            sk("Line"),
            sk("Rectangle"),
            sk("Circle"),
            sk("Trim"),
            sk("Dimension"),
            rb("Undo"),
            slot("Repeat last", Act::Repeat),
        ],
    ),
    (
        Context::SketchEntity,
        [
            sk("Delete"),
            sk("Construction"),
            sk_as("Fix", "Grounded"),
            sk("Dimension"),
            sk("Trim"),
            sk("Offset"),
            sk("Mirror"),
            rb_as("Properties", "Properties panel"),
        ],
    ),
    (
        Context::Face,
        [
            rb_as("Sketch on face", "Start 2D Sketch"),
            rb("Extrude"),
            rb("Fillet"),
            rb("Hole"),
            rb("Shell"),
            rb("Draft"),
            later("Offset face", "moving a face by a distance"),
            rb("Appearance"),
        ],
    ),
    (
        Context::Edge,
        [
            rb("Fillet"),
            rb("Chamfer"),
            slot("Select chain", Act::SelectChain),
            slot("Hide", Act::HideSelected),
            rb("Measure"),
            None,
            None,
            None,
        ],
    ),
    (
        Context::Body,
        [
            rb_as("Move", "Move Body"),
            slot("Hide", Act::HideSelected),
            later("Delete", "deleting a body"),
            rb("Appearance"),
            rb_as("Properties", "Properties panel"),
            rb_as("Mass properties", "Mass Properties"),
            rb("Split"),
            rb("Mirror"),
        ],
    ),
    (
        Context::Empty,
        [
            slot("Repeat last", Act::Repeat),
            rb("Undo"),
            rb("Redo"),
            rb("Fit"),
            rb_as("Home view", "Iso"),
            rb_as("Create sketch", "Start 2D Sketch"),
            slot("Show/Hide", Act::ShowHide),
            rb("Settings"),
        ],
    ),
    (
        Context::Component,
        [
            slot("Isolate", Act::Isolate),
            rb("Ground"),
            slot("Hide", Act::HideSelected),
            rb("Mate"),
            slot("Suppress", Act::ComponentSuppress),
            slot("Open part", Act::OpenPart),
            rb("Measure"),
            rb_as("Properties", "Properties panel"),
        ],
    ),
];

/// The key of the tip of a sector (`tips_data.rs`): the set it is in and its words.
pub fn tip_key(ctx: Context, label: &str) -> String {
    format!("radial:{}:{label}", ctx.name())
}

/// The key of the tip of the small circle in the middle.
pub const CENTRE_TIP: &str = "radial:centre";

/// Every key a radial menu needs a tip for (the test of the tips lists the buttons with it).
pub fn tip_keys() -> Vec<String> {
    let mut keys: Vec<String> = vec![CENTRE_TIP.to_owned()];
    for (ctx, r) in &TABLE {
        keys.extend(r.iter().flatten().map(|s| tip_key(*ctx, s.label)));
    }
    keys
}

/// The sectors of a context.
pub fn row(ctx: Context) -> &'static Row {
    TABLE
        .iter()
        .find(|(c, _)| *c == ctx)
        .map(|(_, r)| r)
        .expect("every context has a row in TABLE")
}

/// Which sector a point is in, from the place the button went down: `None` inside the dead zone.
/// Sector 0 is straight up and they run clockwise, 45 degrees each, each centred on its direction.
pub fn sector_at(offset: Vec2) -> Option<usize> {
    if offset.length() < DEAD_ZONE {
        return None;
    }
    // the angle from straight up, clockwise (the screen's y runs down)
    let angle = offset.x.atan2(-offset.y).rem_euclid(TAU);
    Some(((angle + TAU / 16.0) / (TAU / 8.0)) as usize % SECTORS)
}

/// The direction of the middle of a sector (a unit vector on the screen).
pub fn sector_dir(k: usize) -> Vec2 {
    let a = k as f32 * TAU / 8.0;
    vec2(a.sin(), -a.cos())
}

/// Where the middle of a menu drawn for a button pressed at `p` goes: kept so the whole ring is
/// inside `screen`.
pub fn clamp_centre(p: Pos2, screen: Rect) -> Pos2 {
    let m = RADIUS + 6.0;
    let fit = |v: f32, lo: f32, hi: f32| {
        if lo > hi {
            (lo + hi) / 2.0
        } else {
            v.clamp(lo, hi)
        }
    };
    pos2(
        fit(p.x, screen.left() + m, screen.right() - m),
        fit(p.y, screen.top() + m, screen.bottom() - m),
    )
}

/// What was given last, for "Repeat last".
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Last {
    Ribbon(String),
    Sketch(String),
    Special(Act),
}

/// Where a gesture happens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    /// The 3D view of this document.
    View3d(usize),
    /// The sketch canvas.
    Sketch,
}

/// One sector as it is now.
#[derive(Clone, Debug)]
pub struct Item {
    pub label: &'static str,
    pub act: Act,
    pub enabled: bool,
    /// Why it is grey.
    pub why: Option<String>,
}

/// A gesture in progress.
#[derive(Clone, Debug)]
pub struct Quick {
    pub scope: Scope,
    pub ctx: Context,
    /// Where the right button went down.
    pub press: Pos2,
    /// When (seconds of the window's clock).
    pub t0: f64,
    /// The menu is being drawn.
    pub shown: bool,
    /// Esc was pressed: the button is let go of without anything happening.
    pub cancelled: bool,
    /// The sector the pointer is in now.
    pub hot: Option<usize>,
}

impl Shell {
    // ------------------------------------------------------------------ what a sector can do

    fn ribbon_state(&self, label: &str) -> Result<(), String> {
        if let Some(why) = self.why_grey(label) {
            return Err(why);
        }
        let l = self.live.as_ref();
        match label {
            "Undo" if l.is_none_or(|l| l.undo.is_empty()) => Err("Nothing to undo".into()),
            "Redo" if l.is_none_or(|l| l.redo.is_empty()) => Err("Nothing to redo".into()),
            _ => Ok(()),
        }
    }

    fn sketch_state(label: &str, sketch: Option<&SketchEdit>) -> Result<(), String> {
        match sketch {
            None => Err("Open a sketch first".into()),
            Some(e) => {
                let look = crate::sketchribbon::look_of(e, label);
                if look.enabled {
                    Ok(())
                } else {
                    Err(look.why_not.unwrap_or_else(|| "Not available now".into()))
                }
            }
        }
    }

    /// Whether this can be done now, or why not.
    pub fn quick_state(&self, act: Act, sketch: Option<&SketchEdit>) -> Result<(), String> {
        match act {
            Act::Ribbon(label) => self.ribbon_state(label),
            Act::Sketch(label) => Self::sketch_state(label, sketch),
            Act::Repeat => match &self.last_command {
                None => Err("Nothing to repeat yet".into()),
                Some(Last::Ribbon(n)) => self.ribbon_state(n),
                Some(Last::Sketch(n)) => Self::sketch_state(n, sketch),
                Some(Last::Special(a)) => self.quick_state(*a, sketch),
            },
            Act::HideSelected => match self.docs.get(self.active).and_then(|d| d.selected) {
                Some(_) => Ok(()),
                None => Err("Nothing is selected".into()),
            },
            Act::ShowHide => match self.docs.get(self.active) {
                Some(d) if !d.hidden.is_empty() || d.selected.is_some() => Ok(()),
                _ => Err("Nothing is hidden and nothing is selected".into()),
            },
            Act::SelectChain => match self.docs.get(self.active).and_then(|d| d.selected) {
                Some((_, Some(Element::Edge(_)))) => Ok(()),
                _ => Err("Select an edge first".into()),
            },
            Act::Later(what) => Err(format!("Not made yet: {what}")),
            a => self.menu_state(a),
        }
    }

    /// The sectors of a context as they are now.
    pub fn quick_items(&self, ctx: Context, sketch: Option<&SketchEdit>) -> Vec<Option<Item>> {
        row(ctx)
            .iter()
            .map(|s| {
                s.map(|s| {
                    let state = self.quick_state(s.act, sketch);
                    Item {
                        label: s.label,
                        act: s.act,
                        enabled: state.is_ok(),
                        why: state.err(),
                    }
                })
            })
            .collect()
    }

    /// Remember what was given last, unless it is being given again.
    pub(crate) fn note_last(&mut self, last: Last) {
        if !self.repeating {
            self.last_command = Some(last);
        }
    }

    /// Do what a sector says.
    pub fn quick_run(&mut self, act: Act) {
        match act {
            Act::Ribbon(label) => self.run_command(label),
            Act::Sketch(label) => self.sketch_press(label),
            Act::Repeat => {
                let Some(last) = self.last_command.clone() else {
                    self.status = "Repeat last: nothing has been given yet".into();
                    return;
                };
                self.repeating = true;
                match &last {
                    Last::Ribbon(n) => self.run_command(n),
                    Last::Sketch(n) => self.sketch_press(n),
                    Last::Special(a) => self.quick_run(*a),
                }
                self.repeating = false;
            }
            Act::HideSelected => {
                let i = self.active;
                if let Some((b, _)) = self.docs.get(i).and_then(|d| d.selected) {
                    self.docs[i].hidden.insert(b);
                    self.docs[i].dirty = true;
                    self.status = "Hidden".into();
                }
                self.note_last(Last::Special(act));
            }
            Act::ShowHide => {
                let i = self.active;
                if let Some(d) = self.docs.get_mut(i) {
                    if d.hidden.is_empty() {
                        if let Some((b, _)) = d.selected {
                            d.hidden.insert(b);
                            self.status = "Hidden".into();
                        }
                    } else {
                        d.hidden.clear();
                        self.status = "Everything is shown".into();
                    }
                    d.dirty = true;
                }
                self.note_last(Last::Special(act));
            }
            Act::SelectChain => {
                let i = self.active;
                let chain = self.docs.get(i).and_then(|d| match d.selected {
                    Some((b, Some(Element::Edge(k)))) => d.body(b).map(|body| {
                        crate::selection::tangent_chain(&body.edges, k as usize, 15.0)
                            .into_iter()
                            .rev()
                            .map(|e| (b, Some(Element::Edge(e as u32))))
                            .collect::<Vec<_>>()
                    }),
                    _ => None,
                });
                if let Some(set) = chain {
                    self.status = format!("Selected {}", crate::selection::describe(&set));
                    self.docs[i].select_all(set);
                }
                self.note_last(Last::Special(act));
            }
            Act::Later(what) => self.status = format!("Not made yet: {what}"),
            a => {
                self.menu_run(a);
                self.note_last(Last::Special(a));
            }
        }
    }

    /// Run what a finished gesture asked for. Called where the document is free to be changed:
    /// the 3D view right away, the sketch canvas once the sketch is back in the window.
    pub fn quick_flush(&mut self) {
        if let Some(act) = self.quick_pending.take() {
            self.quick_run(act);
        }
    }

    // ------------------------------------------------------------------ the gesture

    /// The frame a right drag starts: open the menu when it starts on something (or with Ctrl,
    /// on anything), and the switch is on. `under` is asked only then; it says what is under the
    /// pointer (and may select it, as a click would) or `None` for empty space, where a right
    /// drag keeps moving the view. Shift on a face or an edge brings up the set of its body.
    pub fn quick_start(
        &mut self,
        ui: &egui::Ui,
        resp: &egui::Response,
        scope: Scope,
        ctrl_set: Context,
        under: impl FnOnce(&mut Shell) -> Option<Context>,
    ) {
        if !self.radial_menu || self.quick.is_some() {
            return;
        }
        let opening = self.menus.opening;
        let click_dist = ui.ctx().options(|o| o.input_options.max_click_dist);
        let (mods, press, now, t0, latest, held_right, still) = ui.input(|i| {
            let press = i.pointer.press_origin();
            let latest = i.pointer.latest_pos();
            let still = match (press, latest) {
                (Some(a), Some(b)) => (b - a).length() <= click_dist,
                _ => true,
            };
            (
                i.modifiers,
                press,
                i.time,
                i.pointer.press_start_time(),
                latest,
                i.pointer.button_down(PointerButton::Secondary),
                still,
            )
        });
        // the key: held over the view, the ring comes at once round the pointer
        if opening == Opening::Key
            && resp.hovered()
            && !ui.ctx().egui_wants_keyboard_input()
            && ui.input(|i| i.key_pressed(KEY) && !i.modifiers.alt)
            && let Some(at) = latest
        {
            let ctx = if mods.ctrl || mods.command {
                ctrl_set
            } else {
                under(self).unwrap_or(ctrl_set)
            };
            self.menus.by_key = true;
            self.quick = Some(Quick {
                scope,
                ctx,
                press: at,
                t0: now - SHOW_AFTER,
                shown: true,
                cancelled: false,
                hot: None,
            });
            return;
        }
        // holding the right button still: egui calls it a drag once it is too long for a click
        // (`max_click_duration`); until then the window has to look again by itself
        if opening == Opening::Hold && held_right && still && resp.contains_pointer() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(100));
        }
        if !resp.drag_started_by(PointerButton::Secondary) {
            return;
        }
        let Some(press) = press.or_else(|| resp.interact_pointer_pos()) else {
            return;
        };
        let held_still = opening == Opening::Hold && still;
        let ctx = if mods.ctrl || mods.command {
            Some(ctrl_set)
        } else if held_still {
            Some(under(self).unwrap_or(ctrl_set))
        } else {
            under(self)
        };
        let Some(mut ctx) = ctx else {
            return;
        };
        if mods.shift && matches!(ctx, Context::Face | Context::Edge) {
            ctx = Context::Body;
        }
        self.menus.by_key = false;
        self.quick = Some(Quick {
            scope,
            ctx,
            press,
            // a ring opened by holding still is shown at once
            t0: if held_still {
                now - SHOW_AFTER
            } else {
                t0.unwrap_or(now)
            },
            shown: held_still,
            cancelled: false,
            hot: None,
        });
    }

    /// Every frame: follow the pointer, show the menu when it is time, and on letting go run
    /// the command. True while the right button belongs to the menu (the view must not move).
    pub fn quick_step(&mut self, ui: &egui::Ui, scope: Scope, sketch: Option<&SketchEdit>) -> bool {
        let Some(q) = &mut self.quick else {
            return false;
        };
        if q.scope != scope {
            return false;
        }
        let by_key = self.menus.by_key;
        let (now, pos, down, released) = ui.input(|i| {
            let (down, released) = if by_key {
                // a left click chooses too, so the key can be let go of anywhere
                let click = i.pointer.button_pressed(PointerButton::Primary);
                (i.key_down(KEY) && !click, i.key_released(KEY) || click)
            } else {
                (
                    i.pointer.button_down(PointerButton::Secondary),
                    i.pointer.button_released(PointerButton::Secondary),
                )
            };
            (i.time, i.pointer.latest_pos(), down, released)
        });
        let pos = pos.unwrap_or(q.press);
        q.hot = sector_at(pos - q.press);
        let waited = now - q.t0;
        if !q.cancelled && waited >= SHOW_AFTER {
            q.shown = true;
        }
        if down && !released {
            if !q.shown {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_secs_f64(
                        (SHOW_AFTER - waited).max(0.0) + 0.01,
                    ));
            }
            return true;
        }
        // the button is up
        self.menus.by_key = false;
        let Some(q) = self.quick.take() else {
            return true;
        };
        if q.cancelled || !released {
            return true;
        }
        let items = self.quick_items(q.ctx, sketch);
        match q.hot.and_then(|k| items[k].as_ref()) {
            Some(item) if item.enabled => self.quick_pending = Some(item.act),
            Some(item) => {
                self.status = format!(
                    "{}: {}",
                    item.label,
                    item.why.as_deref().unwrap_or("not available now")
                );
            }
            None => {}
        }
        true
    }

    /// Esc: the gesture is given up; the command is not run when the button comes up.
    pub fn quick_escape(&mut self) -> bool {
        match &mut self.quick {
            Some(q) => {
                q.cancelled = true;
                q.shown = false;
                true
            }
            None => false,
        }
    }

    /// Draw the menu, once a frame, over everything.
    pub fn quick_paint(&mut self, ctx: &egui::Context) {
        let Some(q) = self.quick.clone() else {
            return;
        };
        if !q.shown || q.cancelled {
            return;
        }
        let items = self.quick_items(q.ctx, self.sketch.as_ref());
        let v = ctx.global_style().visuals.clone();
        let ground = v.window_fill;
        let ink = v.text_color();
        let weak = v.weak_text_color();
        let hot_fill = v.selection.bg_fill;
        let hot_ink = v.selection.stroke.color;
        let line = v.widgets.noninteractive.bg_stroke.color;
        let c = clamp_centre(q.press, ctx.content_rect());
        let side = RADIUS * 2.0 + 8.0;
        egui::Area::new(Id::new("quick-menu"))
            .order(Order::Foreground)
            .fixed_pos(c - vec2(side / 2.0, side / 2.0))
            .constrain(false)
            .interactable(true)
            .show(ctx, |ui| {
                let (rect, bg) = ui.allocate_exact_size(vec2(side, side), Sense::hover());
                bg.widget_info(|| {
                    WidgetInfo::labeled(
                        WidgetType::Other,
                        true,
                        format!("Quick menu: {}", q.ctx.name()),
                    )
                });
                let p = ui.painter_at(rect);
                p.circle_filled(c, RADIUS, ground);
                // the sector the pointer is in
                if let Some(k) = q.hot
                    && let Some(Some(item)) = items.get(k)
                    && item.enabled
                {
                    let mut pts = vec![c];
                    let (a0, a1) = (-TAU / 16.0, TAU / 16.0);
                    for s in 0..=12 {
                        let a = k as f32 * TAU / 8.0 + a0 + (a1 - a0) * s as f32 / 12.0;
                        pts.push(c + vec2(a.sin(), -a.cos()) * RADIUS);
                    }
                    p.add(Shape::convex_polygon(pts, hot_fill, Stroke::NONE));
                }
                // the thin ring and the lines between the sectors
                p.circle_stroke(c, RADIUS, Stroke::new(1.0, line));
                for k in 0..SECTORS {
                    let a = (k as f32 + 0.5) * TAU / 8.0;
                    let d = vec2(a.sin(), -a.cos());
                    p.line_segment([c + d * DEAD_ZONE, c + d * RADIUS], Stroke::new(1.0, line));
                }
                p.circle_filled(c, DEAD_ZONE, ground);
                p.circle_stroke(c, DEAD_ZONE, Stroke::new(1.0, line));
                p.circle_filled(c, 3.0, ink);
                // the words
                for (k, item) in items.iter().enumerate() {
                    let Some(item) = item else { continue };
                    let at = c + sector_dir(k) * LABEL_RADIUS;
                    let hot = q.hot == Some(k) && item.enabled;
                    let colour = match (item.enabled, hot) {
                        (_, true) => hot_ink,
                        (true, false) => ink,
                        (false, _) => weak,
                    };
                    let later = matches!(item.act, Act::Later(_));
                    let y = if later { -6.0 } else { 0.0 };
                    p.text(
                        at + vec2(0.0, y),
                        Align2::CENTER_CENTER,
                        item.label,
                        FontId::proportional(13.5),
                        colour,
                    );
                    if later {
                        p.text(
                            at + vec2(0.0, 8.0),
                            Align2::CENTER_CENTER,
                            "not made yet",
                            FontId::proportional(11.0),
                            weak,
                        );
                    }
                    let spot = Rect::from_center_size(at, vec2(92.0, 26.0));
                    let r = ui.interact(spot, Id::new(("quick-sector", k)), Sense::hover());
                    r.widget_info(|| {
                        WidgetInfo::labeled(
                            WidgetType::Button,
                            item.enabled,
                            format!("Quick menu sector {}", item.label),
                        )
                    });
                }
                self.quick_tip(ui, c, &q, &items);
            });
    }

    /// The tooltip of what the pointer is on: the sector, or the small circle in the middle.
    /// Short after the pointer has rested a moment, the long one once the wheel is pressed; both
    /// are put away when the pointer moves to another sector. Grey sectors have one too, with
    /// the reason they are grey.
    fn quick_tip(&self, ui: &egui::Ui, c: Pos2, q: &Quick, items: &[Option<Item>]) {
        let ctx = ui.ctx();
        let state_id = Id::new("quick-tip-state");
        let pointer = ctx.input(|i| i.pointer.latest_pos());
        let target = pointer
            .filter(|p| (*p - c).length() <= RADIUS)
            .and_then(|_| match q.hot {
                None => Some((CENTRE_TIP.to_owned(), "Cancel".to_owned(), None)),
                Some(k) => items.get(k).and_then(Option::as_ref).map(|it| {
                    (
                        tip_key(q.ctx, it.label),
                        it.label.to_owned(),
                        it.why.clone(),
                    )
                }),
            });
        let Some((key, title, why)) = target else {
            ctx.data_mut(|d| d.remove::<(String, f64, bool)>(state_id));
            return;
        };
        let now = ctx.input(|i| i.time);
        let (mut since, mut open) = (now, false);
        if let Some((k, s, o)) = ctx.data(|d| d.get_temp::<(String, f64, bool)>(state_id))
            && k == key
        {
            (since, open) = (s, o);
        }
        if ctx.input(|i| i.pointer.button_pressed(PointerButton::Middle)) {
            open = !open;
        }
        ctx.data_mut(|d| d.insert_temp(state_id, (key.clone(), since, open)));
        let Some((short, long)) = crate::tips::tip(&key) else {
            return;
        };
        let delay = f64::from(ctx.global_style().interaction.tooltip_delay);
        if !open && now - since < delay {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(
                (delay - (now - since)).max(0.0) + 0.01,
            ));
            return;
        }
        let _ = crate::tips::frameless(egui::Tooltip::always_open(
            ctx.clone(),
            ui.layer_id(),
            Id::new("quick-tip"),
            egui::PopupAnchor::Pointer,
        ))
        .show(|ui| crate::tips::fill(ui, &title, short, long, open, why.as_deref()));
    }

    // ------------------------------------------------------------------ what is under the pointer

    /// The set of commands for what the 3D view of document `i` has under the pointer, and the
    /// thing is selected as a click would select it (unless it is selected already).
    pub fn quick_under_3d(&mut self, i: usize) -> Option<Context> {
        let d = self.docs.get_mut(i)?;
        let h = d.hovered?;
        if !d.selected_set().contains(&h) {
            d.select(Some(h));
        }
        // in an assembly a body is a placed part
        if d.kind == crate::docs::Kind::Assembly && d.assembly.is_some() {
            return Some(Context::Component);
        }
        Some(match h.1 {
            Some(Element::Face(_)) => Context::Face,
            Some(Element::Edge(_)) => Context::Edge,
            None => Context::Body,
        })
    }
}
