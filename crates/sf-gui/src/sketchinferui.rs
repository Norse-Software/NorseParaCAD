//! Inference while drawing, in the window: the suggestion under the pointer (a short mark beside
//! it and a dashed guide line), the numbers typed while drawing (a box beside the shape: Tab to
//! the next number, Enter places the click, Esc cancels), the line under the canvas that says
//! what a click will add and that Shift draws without it, and the switch in Settings > Sketch.
//! What is suggested and what the command is asked to add is worked out in `sketchinfer`.

use eframe::egui::{self, Event, FontId, Key, Modifiers, Pos2, Rect, Stroke, vec2};

use crate::shell::Shell;
use crate::sketchedit::{SketchView, Snap, SnapKind, V2};
use crate::sketchinfer::{self as inf, Inference, Typing};
use crate::sketchui::SketchEdit;

/// Whether a key is one of those typing a number while drawing uses (so that it is not also a
/// shortcut then: 1 to 4 are the standard views).
pub fn number_key(k: Key) -> bool {
    matches!(
        k,
        Key::Num0
            | Key::Num1
            | Key::Num2
            | Key::Num3
            | Key::Num4
            | Key::Num5
            | Key::Num6
            | Key::Num7
            | Key::Num8
            | Key::Num9
            | Key::Period
            | Key::Comma
            | Key::Minus
    )
}

impl SketchEdit {
    /// The direction band of inference, in millimetres.
    pub fn band(&self) -> f64 {
        inf::BAND_PX / self.cam.scale
    }

    /// Whether constraints are inferred for the click to come: switched on in Settings > Sketch,
    /// and Shift not held.
    pub fn inferring(&self) -> bool {
        self.infer && !self.infer_held
    }

    /// What the place `s` (snapped) suggests for the click to come, and where the click then
    /// lands.
    pub fn infer_at(&self, view: &SketchView, s: Snap) -> (Snap, Option<Inference>) {
        let hint = inf::infer(
            view,
            self.tool,
            &self.clicks,
            s,
            self.reach(),
            self.band(),
            self.inferring(),
        );
        // lined up with a point or the origin, when nothing stronger holds the place (a level
        // or upright line keeps its direction and slides to line up)
        let free = match &hint {
            None if matches!(s.kind, SnapKind::Free | SnapKind::Grid) => [true, true],
            Some(h) if h.kinds == [inf::Kind::Horizontal] => [true, false],
            Some(h) if h.kinds == [inf::Kind::Vertical] => [false, true],
            _ => [false, false],
        };
        let from = hint.as_ref().map_or(s.at, |h| h.at);
        // what it lined up with is held too (`horizontal` or `vertical` between the points)
        let (to, hint) = if self.inferring() {
            let (to, with) =
                inf::align_marks(view, &self.clicks, from, self.band(), free, &self.acquired);
            (
                to,
                inf::with_alignment(self.tool, &self.clicks, hint, to, with),
            )
        } else {
            (from, hint)
        };
        (
            Snap {
                at: to,
                kind: s.kind,
            },
            hint,
        )
    }

    /// Whether numbers can be typed for the click to come (a length once a line has its start).
    pub fn takes_numbers(&self) -> bool {
        !self.clicks.is_empty() && !inf::fields(self.tool, self.clicks.len()).is_empty()
    }

    fn cursor(&self) -> Option<V2> {
        self.hover
            .map(|h| h.at)
            .or(self.last_hover)
            .or(self.clicks.last().copied())
    }

    /// Where the shape being drawn reaches to: where the typed numbers put the next click, else
    /// the pointer.
    pub fn drawn_to(&self) -> Option<V2> {
        let c = self.cursor()?;
        match &self.typing {
            Some(t) => inf::typed_point(self.tool, &self.clicks, c, t.values()).or(Some(c)),
            None => self.hover.map(|h| h.at),
        }
    }

    /// Enter (or a click) while numbers are typed: the click goes where they put it, with what
    /// was suggested that still holds, and the numbers become dimensions when the shape is drawn.
    /// Returns what to say when they cannot be used.
    pub fn accept_typed(&mut self) -> Option<String> {
        let t = self.typing.take()?;
        let names = inf::fields(self.tool, self.clicks.len());
        if let Some(bad) = (0..names.len()).find(|i| t.bad(*i)) {
            let said = format!("{} is not a number: {}", names[bad], t.text[bad].trim());
            self.typing = Some(t);
            return Some(said);
        }
        let values = t.values();
        let Some(c) = self.cursor() else {
            self.typing = Some(t);
            return None;
        };
        let Some(at) = inf::typed_point(self.tool, &self.clicks, c, values) else {
            let said = format!("{} must be more than 0", names.first().unwrap_or(&"It"));
            self.typing = Some(t);
            return Some(said);
        };
        let k = self.clicks.len();
        self.hint = inf::keep_after_typing(self.tool, self.hint.as_ref(), values, at);
        if !values.is_empty() {
            self.typed.push((k, values));
        }
        self.click(at)
    }

    /// The keys of typing while drawing: digits (and `.`, `,`, `-`) start the box or go into it,
    /// Backspace takes one back, Tab goes to the next number, Enter places the click. (Esc is
    /// the window's: it reaches `escape`.) Returns what to say.
    pub fn type_keys(&mut self, ui: &egui::Ui) -> Option<String> {
        if !self.takes_numbers() {
            self.typing = None;
            return None;
        }
        // a Tab while typing is the box's: it goes to the next number, and does not move the
        // keyboard focus to a button or a text field (egui gives it away at the start of the
        // frame, so it is taken back)
        let n = inf::fields(self.tool, self.clicks.len()).len();
        if self.typing.is_some() && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Tab)) {
            if let Some(t) = self.typing.as_mut() {
                t.tab(n);
            }
            ui.ctx().memory_mut(|m| {
                m.move_focus(egui::FocusDirection::None);
                if let Some(f) = m.focused() {
                    m.surrender_focus(f);
                }
            });
        }
        if ui.ctx().egui_wants_keyboard_input() {
            return None;
        }
        let typed: String = ui.input(|i| {
            i.events
                .iter()
                .filter_map(|e| match e {
                    Event::Text(s) => Some(s.as_str()),
                    _ => None,
                })
                .collect::<String>()
        });
        let typed: String = typed
            .chars()
            .filter(|c| c.is_ascii_digit() || matches!(c, '.' | ',' | '-'))
            .collect();
        if !typed.is_empty() {
            match &mut self.typing {
                Some(t) => t.push(&typed),
                None => self.typing = Some(Typing::starting(&typed)),
            }
        }
        let t = self.typing.as_mut()?;
        if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Backspace)) {
            t.backspace();
        }
        if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) {
            return self.accept_typed();
        }
        None
    }

    /// The words under the canvas beside the prompt: what a click adds (and that Shift draws
    /// without it), or what is being typed and the keys of it.
    pub fn infer_words(&self) -> Option<String> {
        if let Some(t) = &self.typing {
            let names = inf::fields(self.tool, self.clicks.len());
            let name = names.get(t.field).unwrap_or(&"number");
            let next = if names.len() > 1 {
                format!(
                    ", Tab: {}",
                    names[(t.field + 1) % names.len()].to_lowercase()
                )
            } else {
                String::new()
            };
            return Some(format!(
                "Typing the {}{next}, Enter: place it, Esc: cancel",
                name.to_lowercase()
            ));
        }
        if inf::role(self.tool, self.clicks.len()).is_none() {
            return self.takes_numbers().then(|| self.type_words()).flatten();
        }
        if self.infer && self.infer_held {
            return Some("Shift held: drawn without inferred constraints".into());
        }
        if let Some(h) = &self.hint {
            return Some(format!(
                "{}: the click adds it (hold Shift to draw without)",
                h.label()
            ));
        }
        self.type_words()
    }

    fn type_words(&self) -> Option<String> {
        let names = inf::fields(self.tool, self.clicks.len());
        (!self.clicks.is_empty() && !names.is_empty()).then(|| {
            format!(
                "Type a number for the {}",
                names.first().unwrap_or(&"length").to_lowercase()
            )
        })
    }
}

/// The suggestion on the canvas, and the box of the typed numbers.
pub fn paint(
    painter: &egui::Painter,
    e: &SketchEdit,
    v: &SketchView,
    at: &impl Fn(V2) -> Pos2,
    t: &crate::theme::Tokens,
) {
    // what the place under the pointer lines up with
    if e.tool.snaps()
        && e.inferring()
        && let Some(h) = e.hover
    {
        for (a, b) in inf::guides(v, &e.clicks, h.at) {
            painter.extend(egui::Shape::dashed_line(
                &[at(a), at(b)],
                Stroke::new(1.0, t.text_muted),
                4.0,
                4.0,
            ));
        }
    }
    if let Some(h) = e.hint.as_ref().filter(|_| e.hover.is_some()) {
        let mark = t.accent;
        // the curves it holds the shape to
        for id in h.kinds.iter().filter_map(|k| k.curve()) {
            if let Some(ent) = v.entity(id) {
                for line in v.outlines(ent, 64) {
                    let pts: Vec<Pos2> = line.into_iter().map(at).collect();
                    if pts.len() >= 2 {
                        painter.add(egui::Shape::line(pts, Stroke::new(3.0, mark)));
                    }
                }
            }
        }
        // the points it is held level or upright with: their guides in the colour of the mark
        for k in &h.kinds {
            if let inf::Kind::Level(m) | inf::Kind::Upright(m) = *k
                && let Some(from) = inf::mark_at(v, &e.clicks, m)
            {
                painter.extend(egui::Shape::dashed_line(
                    &[at(from), at(h.at)],
                    Stroke::new(1.2, mark),
                    5.0,
                    4.0,
                ));
            }
        }
        if let Some((a, b)) = h.guide {
            painter.extend(egui::Shape::dashed_line(
                &[at(a), at(b)],
                Stroke::new(1.2, mark),
                5.0,
                4.0,
            ));
        }
        let c = at(h.at);
        let galley = painter.layout_no_wrap(h.glyph(), FontId::monospace(12.0), t.text_on_accent);
        let r = Rect::from_min_size(c + vec2(12.0, 8.0), galley.size() + vec2(6.0, 2.0));
        painter.rect_filled(r, 3.0, mark);
        painter.galley(r.min + vec2(3.0, 1.0), galley, t.text_on_accent);
    }
    let Some(typing) = &e.typing else {
        return;
    };
    let names = inf::fields(e.tool, e.clicks.len());
    let (Some(start), Some(end)) = (e.clicks.last().copied(), e.drawn_to()) else {
        return;
    };
    // beside the middle of what is drawn
    let mid = at([(start[0] + end[0]) / 2.0, (start[1] + end[1]) / 2.0]);
    let mut x = mid.x + 10.0;
    let y = mid.y - 30.0;
    for (i, name) in names.iter().enumerate() {
        let active = i == typing.field;
        let text = format!(
            "{name} {}{}",
            typing.text[i.min(1)],
            if active { "|" } else { "" }
        );
        let colour = if active { t.text } else { t.text_muted };
        let galley = painter.layout_no_wrap(text, FontId::monospace(12.0), colour);
        let r = Rect::from_min_size(egui::pos2(x, y), galley.size() + vec2(10.0, 6.0));
        let edge = if typing.bad(i) {
            t.danger
        } else if active {
            t.accent
        } else {
            t.border
        };
        painter.rect_filled(r, 3.0, t.surface);
        painter.rect_stroke(
            r,
            3.0,
            Stroke::new(if active { 1.5 } else { 1.0 }, edge),
            egui::StrokeKind::Middle,
        );
        painter.galley(r.min + vec2(5.0, 3.0), galley, colour);
        x = r.max.x + 6.0;
    }
}

impl Shell {
    /// Settings > Sketch.
    pub(crate) fn settings_sketch(&mut self, ui: &mut egui::Ui) {
        let mut on = self.sketch_infer;
        let c = crate::theme::paint::checkbox(ui, &mut on, "Infer constraints while drawing");
        c.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::WidgetType::Checkbox,
                true,
                on,
                "Infer constraints while drawing",
            )
        });
        crate::tips::on(
            c,
            "settings:Infer constraints",
            "Infer constraints while drawing",
            None,
        );
        self.sketch_infer = on;
    }

    /// Whether a sketch is drawing a shape that takes typed numbers now: the number keys are
    /// then not shortcuts.
    pub fn sketch_takes_numbers(&self) -> bool {
        self.sketch.as_ref().is_some_and(SketchEdit::takes_numbers)
    }
}
