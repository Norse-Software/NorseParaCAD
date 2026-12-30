//! The edit tools of the sketch window: trim, extend, split, offset, fillet and chamfer of a
//! corner, mirror, the two patterns, move, copy, rotate and scale. Each takes clicks (and numbers
//! typed in the row under the toolbar) and sends the command an agent would send, nothing more:
//! `sketch.trim`, `sketch.offset` and so on. The sketch is read again after it and Undo is the
//! session's.

use eframe::egui::{self, WidgetInfo, WidgetType};
use serde_json::json;

use crate::sketchedit::{Pick, SketchView, Tool, V2, dist};
use crate::sketchui::SketchEdit;

/// Which side an offset goes to, when it is chosen by a button and not by a click.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OffsetSide {
    Inside,
    Outside,
    Left,
    Right,
}

impl OffsetSide {
    pub const ALL: [OffsetSide; 4] = [
        OffsetSide::Inside,
        OffsetSide::Outside,
        OffsetSide::Left,
        OffsetSide::Right,
    ];

    /// The word the command takes.
    pub fn word(self) -> &'static str {
        match self {
            OffsetSide::Inside => "inside",
            OffsetSide::Outside => "outside",
            OffsetSide::Left => "left",
            OffsetSide::Right => "right",
        }
    }

    /// The name of its button.
    pub fn label(self) -> &'static str {
        match self {
            OffsetSide::Inside => "Offset inside",
            OffsetSide::Outside => "Offset outside",
            OffsetSide::Left => "Offset left",
            OffsetSide::Right => "Offset right",
        }
    }
}

/// What is typed in the row under the toolbar, as typed.
#[derive(Debug, Clone, PartialEq)]
pub struct EditOpts {
    pub radius: String,
    pub chamfer: String,
    pub offset: String,
    pub side: OffsetSide,
    pub count: String,
    pub total_angle: String,
    pub angle: String,
    pub factor: String,
    /// Rotate and scale leave the originals and make copies.
    pub keep: bool,
}

impl Default for EditOpts {
    fn default() -> EditOpts {
        EditOpts {
            radius: "5".into(),
            chamfer: "3".into(),
            // empty: the distance follows the pointer; a number typed here is used as it stands
            offset: String::new(),
            side: OffsetSide::Inside,
            count: "3".into(),
            total_angle: "360".into(),
            angle: "90".into(),
            factor: "2".into(),
            keep: false,
        }
    }
}

fn number(text: &str, what: &str) -> Result<f64, String> {
    match text.trim().parse::<f64>() {
        Ok(n) if n.is_finite() => Ok(n),
        _ => Err(format!(
            "{what} needs a number: \"{}\" is not one.",
            text.trim()
        )),
    }
}

fn count(text: &str) -> Result<usize, String> {
    text.trim().parse::<usize>().map_err(|_| {
        format!(
            "The count needs a whole number: \"{}\" is not one.",
            text.trim()
        )
    })
}

/// The curve nearest a place within `tol` millimetres (a point of the sketch does not hide it).
pub fn pick_entity(view: &SketchView, p: V2, tol: f64) -> Option<u64> {
    view.entities
        .iter()
        .map(|e| (view.distance_to(e, p), e.id))
        .filter(|(d, _)| *d <= tol)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, id)| id)
}

impl SketchEdit {
    /// The curves of the selection, in the order they were picked.
    pub fn selected_entities(&self) -> Vec<u64> {
        self.selection
            .iter()
            .filter_map(|s| match s {
                Pick::Entity(i) => Some(*i),
                Pick::Point(_) => None,
            })
            .collect()
    }

    /// What to tell the person about the next click: the tool's own line, but the tools that
    /// work on a selection ask for it first.
    pub fn prompt(&self) -> &'static str {
        if self.tool.takes_selection() && self.selected_entities().is_empty() {
            return match self.tool {
                Tool::Offset => "Offset: click the curves to offset (Shift adds more)",
                Tool::Mirror => "Mirror: click the curves to mirror (Shift adds more)",
                Tool::LinearPattern => {
                    "Repeat linear: click the curves to repeat (Shift adds more)"
                }
                Tool::CircularPattern => {
                    "Repeat circular: click the curves to repeat (Shift adds more)"
                }
                Tool::Move => "Move: click the curves to move (Shift adds more)",
                Tool::Copy => "Copy: click the curves to copy (Shift adds more)",
                Tool::Rotate => "Rotate: click the curves to turn (Shift adds more)",
                _ => "Scale: click the curves to scale (Shift adds more)",
            };
        }
        match self.tool {
            Tool::Offset => {
                "Offset: move to set the distance, click to place it, or type a distance and press Enter (Shift adds curves)"
            }
            Tool::Mirror => "Mirror: click the axis line (Shift adds curves)",
            Tool::LinearPattern if self.clicks.is_empty() => {
                "Repeat linear: click a base point (Shift adds curves)"
            }
            Tool::CircularPattern => "Repeat circular: click the centre (Shift adds curves)",
            Tool::Move if self.clicks.is_empty() => "Move: click a base point (Shift adds curves)",
            Tool::Copy if self.clicks.is_empty() => "Copy: click a base point (Shift adds curves)",
            Tool::Rotate => "Rotate: click the centre to turn about (Shift adds curves)",
            Tool::Scale => "Scale: click the point to scale about (Shift adds curves)",
            t => t.prompt(self.clicks.len()),
        }
    }

    /// A click with an edit tool. `raw` is the place clicked, `snapped` the same drawn to a point
    /// or the grid. Sends the command the tool stands for, or says why not.
    pub fn edit_click(
        &mut self,
        view: &SketchView,
        raw: V2,
        snapped: V2,
        shift: bool,
    ) -> Option<String> {
        let hit = pick_entity(view, raw, self.reach());
        match self.tool {
            Tool::Trim | Tool::Extend | Tool::Split => {
                let Some(id) = hit else {
                    return Some("Click on a line, arc or circle".into());
                };
                match self.tool {
                    Tool::Trim => self.send("sketch.trim", json!({"entity": id, "at": raw})),
                    Tool::Extend => self.send("sketch.extend", json!({"entity": id, "end": raw})),
                    _ => self.send("sketch.split", json!({"entity": id, "at": raw})),
                }
                None
            }
            Tool::Fillet | Tool::Chamfer => {
                // a click on a point of the sketch names that very corner
                let corner = view
                    .points
                    .iter()
                    .filter(|p| dist(p.at, raw) <= self.reach())
                    .min_by(|a, b| dist(a.at, raw).total_cmp(&dist(b.at, raw)))
                    .map_or(raw, |p| p.at);
                if self.tool == Tool::Fillet {
                    match number(&self.opts.radius, "The radius") {
                        Ok(r) => self.send("sketch.fillet", json!({"corner": corner, "radius": r})),
                        Err(why) => return Some(why),
                    }
                } else {
                    match number(&self.opts.chamfer, "The distance") {
                        Ok(d) => {
                            self.send("sketch.chamfer", json!({"corner": corner, "distance": d}));
                        }
                        Err(why) => return Some(why),
                    }
                }
                None
            }
            _ => self.selection_click(view, hit, raw, snapped, shift),
        }
    }

    /// The tools that act on a selection: the first clicks pick the curves, the next one (without
    /// Shift) is the tool's own.
    fn selection_click(
        &mut self,
        view: &SketchView,
        hit: Option<u64>,
        raw: V2,
        snapped: V2,
        shift: bool,
    ) -> Option<String> {
        let picked = self.selected_entities();
        if picked.is_empty() || shift {
            return match hit {
                Some(id) => {
                    self.select(Some(Pick::Entity(id)), true);
                    None
                }
                None if picked.is_empty() => Some("Click a curve to start with".into()),
                None => None,
            };
        }
        let tool = self.tool;
        let o = self.opts.clone();
        let sent = match tool {
            Tool::Offset => self.offset_distance(view, raw).map(|d| {
                self.send(
                    "sketch.offset",
                    json!({"entities": picked, "distance": d, "toward": raw}),
                );
            }),
            Tool::Mirror => {
                match hit.filter(|id| view.entity(*id).is_some_and(|e| e.kind == "line")) {
                    Some(axis) if !picked.contains(&axis) => {
                        self.send(
                            "sketch.mirror",
                            json!({"entities": picked, "axis_line": axis}),
                        );
                        Ok(())
                    }
                    _ => Err(
                        "Click a line of the sketch that is not selected: it is the axis."
                            .to_owned(),
                    ),
                }
            }
            Tool::LinearPattern | Tool::Move | Tool::Copy => {
                if self.clicks.is_empty() {
                    self.clicks.push(snapped);
                    return None;
                }
                let base = self.clicks[0];
                self.clicks.clear();
                let delta = [snapped[0] - base[0], snapped[1] - base[1]];
                match tool {
                    Tool::Move => {
                        self.send("sketch.move", json!({"entities": picked, "delta": delta}));
                        Ok(())
                    }
                    Tool::Copy => {
                        self.send("sketch.copy", json!({"entities": picked, "delta": delta}));
                        Ok(())
                    }
                    _ => count(&o.count).map(|n| {
                        self.send(
                            "sketch.pattern_linear",
                            json!({"entities": picked, "count": n, "spacing": delta}),
                        );
                    }),
                }
            }
            Tool::CircularPattern => count(&o.count).and_then(|n| {
                number(&o.total_angle, "The angle").map(|a| {
                    self.send(
                        "sketch.pattern_circular",
                        json!({"entities": picked, "count": n, "center": snapped,
                               "total_angle_deg": a}),
                    );
                })
            }),
            Tool::Rotate => number(&o.angle, "The angle").map(|a| {
                self.send(
                    "sketch.rotate",
                    json!({"entities": picked, "angle_deg": a, "about": snapped,
                           "copy": o.keep}),
                );
            }),
            _ => number(&o.factor, "The factor").map(|f| {
                self.send(
                    "sketch.scale",
                    json!({"entities": picked, "factor": f, "about": snapped, "copy": o.keep}),
                );
            }),
        };
        sent.err()
    }

    /// How far an offset goes when the pointer is at `cursor`: the number typed in the row if
    /// there is one, else how far the pointer is from the picked curves (drawn to the grid
    /// when snapping is on).
    pub fn offset_distance(&self, view: &SketchView, cursor: V2) -> Result<f64, String> {
        if !self.opts.offset.trim().is_empty() {
            return number(&self.opts.offset, "The distance").and_then(|d| {
                if d > 0.0 {
                    Ok(d)
                } else {
                    Err("The distance must be more than zero.".to_owned())
                }
            });
        }
        let d = self
            .selected_entities()
            .iter()
            .filter_map(|id| view.entity(*id))
            .map(|e| view.distance_to(e, cursor))
            .fold(f64::INFINITY, f64::min);
        let d = match self.grid() {
            Some(g) if g > 0.0 => (d / g).round() * g,
            _ => d,
        };
        if d.is_finite() && d > 1e-9 {
            Ok(d)
        } else {
            Err("Move the pointer away from the curves to set the distance".to_owned())
        }
    }

    /// The copy an offset would make now, drawn along with the pointer. Lines move parallel,
    /// circles and arcs gain or lose radius; where several curves are picked the side is the
    /// pointer's side of the nearest one, taken towards or away from the middle of them all.
    /// (A chain's corners are only joined up by the real offset, after the click.)
    pub fn offset_preview(&self) -> Vec<crate::sketchedit::Shape> {
        use crate::sketchedit::Shape;
        let (Some(view), Some(h)) = (&self.view, self.hover) else {
            return vec![];
        };
        if self.tool != Tool::Offset {
            return vec![];
        }
        let cursor = h.at;
        let picked: Vec<&crate::sketchedit::SEntity> = self
            .selected_entities()
            .iter()
            .filter_map(|id| view.entity(*id))
            .collect();
        let Ok(d) = self.offset_distance(view, cursor) else {
            return vec![];
        };
        let Some(nearest) = picked.iter().min_by(|a, b| {
            view.distance_to(a, cursor)
                .total_cmp(&view.distance_to(b, cursor))
        }) else {
            return vec![];
        };
        // the middle of everything picked
        let ends: Vec<V2> = picked
            .iter()
            .flat_map(|e| e.points.iter().filter_map(|p| view.at(*p)))
            .collect();
        let mid = [
            ends.iter().map(|p| p[0]).sum::<f64>() / ends.len().max(1) as f64,
            ends.iter().map(|p| p[1]).sum::<f64>() / ends.len().max(1) as f64,
        ];
        let side_of = |a: V2, b: V2, p: V2| -> f64 {
            ((b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])).signum()
        };
        // towards the middle (`true`) or away from it
        let inward = match nearest.kind.as_str() {
            "line" => view
                .line_ends(nearest)
                .is_some_and(|(a, b)| side_of(a, b, cursor) == side_of(a, b, mid)),
            _ => view
                .centre(nearest)
                .is_some_and(|c| dist(c, cursor) < nearest.radius),
        };
        let mut out = vec![];
        for e in &picked {
            match e.kind.as_str() {
                "line" => {
                    let Some((a, b)) = view.line_ends(e) else {
                        continue;
                    };
                    let len = dist(a, b);
                    if len < 1e-9 {
                        continue;
                    }
                    // the left-hand normal, then the sign that takes it to the wanted side
                    let n = [-(b[1] - a[1]) / len, (b[0] - a[0]) / len];
                    let toward = if picked.len() == 1 { cursor } else { mid };
                    let left = side_of(a, b, toward);
                    let sign = if picked.len() == 1 || inward {
                        left
                    } else {
                        -left
                    };
                    let (dx, dy) = (n[0] * d * sign, n[1] * d * sign);
                    out.push(Shape::Line([a[0] + dx, a[1] + dy], [b[0] + dx, b[1] + dy]));
                }
                "circle" | "arc" => {
                    let Some(c) = view.centre(e) else {
                        continue;
                    };
                    let r = if picked.len() == 1 {
                        if dist(c, cursor) < e.radius {
                            e.radius - d
                        } else {
                            e.radius + d
                        }
                    } else if inward {
                        e.radius - d
                    } else {
                        e.radius + d
                    };
                    if r <= 1e-9 {
                        continue;
                    }
                    out.push(if e.kind == "circle" {
                        Shape::Circle(c, r)
                    } else {
                        Shape::Arc(c, r, e.start_deg, e.end_deg)
                    });
                }
                _ => {}
            }
        }
        out
    }

    /// Enter in the distance box: the typed distance, on the side the pointer was last on.
    pub fn offset_typed_enter(&mut self) -> Option<String> {
        let picked = self.selected_entities();
        if picked.is_empty() {
            return Some("Click the curves to offset first".into());
        }
        let Some(at) = self.last_hover else {
            return Some("Move the pointer to the side the copy goes to, or click it".into());
        };
        let view = self.view.clone()?;
        match self.offset_distance(&view, at) {
            Ok(d) => {
                self.send(
                    "sketch.offset",
                    json!({"entities": picked, "distance": d, "toward": at}),
                );
                None
            }
            Err(why) => Some(why),
        }
    }

    /// The Offset button's other way: the side by name, and no click.
    pub fn offset_by_side(&mut self) -> Option<String> {
        let picked = self.selected_entities();
        if picked.is_empty() {
            return Some("Click the curves to offset first".into());
        }
        if self.opts.offset.trim().is_empty() {
            return Some("Type the distance first, or click the side on the canvas".into());
        }
        match number(&self.opts.offset, "The distance") {
            Ok(d) => {
                let side = self.opts.side.word();
                self.send(
                    "sketch.offset",
                    json!({"entities": picked, "distance": d, "side": side}),
                );
                None
            }
            Err(why) => Some(why),
        }
    }

    /// Mirror about one of the sketch's own axes.
    pub fn mirror_about(&mut self, axis: &str) -> Option<String> {
        let picked = self.selected_entities();
        if picked.is_empty() {
            return Some("Click the curves to mirror first".into());
        }
        self.send(
            "sketch.mirror",
            json!({"entities": picked, "axis_line": axis}),
        );
        None
    }
}

fn field(ui: &mut egui::Ui, caption: &str, name: &str, text: &mut String) {
    ui.label(caption);
    let t = ui.add(egui::TextEdit::singleline(text).desired_width(56.0));
    t.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, name));
}

/// The row of numbers and choices of the tool in use. Returns what to say, if anything.
pub fn options_row(ui: &mut egui::Ui, e: &mut SketchEdit) -> Option<String> {
    let mut said = None;
    let has = !e.selected_entities().is_empty();
    match e.tool {
        Tool::Fillet => field(ui, "Radius (mm)", "Fillet radius", &mut e.opts.radius),
        Tool::Chamfer => field(ui, "Distance (mm)", "Chamfer distance", &mut e.opts.chamfer),
        Tool::Offset => {
            // empty: the distance follows the pointer
            ui.label("Distance (mm)");
            let t = ui.add(
                egui::TextEdit::singleline(&mut e.opts.offset)
                    .desired_width(56.0)
                    .hint_text("pointer"),
            );
            t.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, "Offset distance"));
            if t.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                said = e.offset_typed_enter();
            }
            ui.label("Side");
            for s in OffsetSide::ALL {
                let on = e.opts.side == s;
                let text = s.label().trim_start_matches("Offset ");
                let r = ui.selectable_label(on, text);
                r.widget_info(|| {
                    WidgetInfo::selected(WidgetType::SelectableLabel, true, on, s.label())
                });
                let r = crate::tips::on(r, &format!("sketch:{}", s.label()), s.label(), None);
                if r.clicked() {
                    e.opts.side = s;
                }
            }
            let name = "Apply offset";
            let b = ui.add_enabled(has, egui::Button::new(name));
            b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, has, name));
            let b = crate::tips::on(b, "sketch:Apply offset", name, None);
            if b.clicked() {
                said = e.offset_by_side();
            }
        }
        Tool::Mirror => {
            for (name, axis) in [("Mirror about X axis", "x"), ("Mirror about Y axis", "y")] {
                let b = ui.add_enabled(has, egui::Button::new(name));
                b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, has, name));
                let b = crate::tips::on(b, &format!("sketch:{name}"), name, None);
                if b.clicked() {
                    said = e.mirror_about(axis);
                }
            }
        }
        Tool::LinearPattern => field(ui, "Copies in all", "Pattern count", &mut e.opts.count),
        Tool::CircularPattern => {
            field(ui, "Copies in all", "Pattern count", &mut e.opts.count);
            field(
                ui,
                "Total angle (degrees)",
                "Pattern total angle",
                &mut e.opts.total_angle,
            );
        }
        Tool::Rotate | Tool::Scale => {
            if e.tool == Tool::Rotate {
                field(ui, "Angle (degrees)", "Rotate angle", &mut e.opts.angle);
            } else {
                field(ui, "Factor", "Scale factor", &mut e.opts.factor);
            }
            let name = "Keep originals";
            let r = crate::theme::paint::checkbox(ui, &mut e.opts.keep, name);
            let keep = e.opts.keep;
            r.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, true, keep, name));
            crate::tips::on(r, "sketch:Keep originals", name, None);
        }
        _ => {}
    }
    said
}
