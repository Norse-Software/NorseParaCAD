//! The Sketch tab of the ribbon: it is there while a sketch is open. Each of its buttons does
//! what the matching tool, constraint or option of the sketch does (`SketchEdit::choose`,
//! `apply_constraint`, `delete_selected` ...), so the ribbon holds no logic of its own: it says
//! which button is which, whether it can be used now (and why not), and whether it is pressed in.

use std::collections::HashMap;

use crate::ribbon::Look;
use crate::shell::Shell;
use crate::sketchedit::Tool;
use crate::sketchui::SketchEdit;

/// What a button of the Sketch tab stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Tool(Tool),
    /// A constraint or dimension, by the name `propose` knows.
    Constraint(&'static str),
    Construction,
    SnapToGrid,
    ShowGrid,
    AutoConstrain,
    /// Colour the geometry that is not yet held.
    FreeColour,
    ShowFormulas,
    Delete,
    Finish,
    ImportDxf,
    ExportDxf,
}

/// The button that has this label in the Sketch tab.
pub fn button(label: &str) -> Option<Button> {
    use Button::{Constraint as C, Tool as T};
    Some(match label {
        "Select" => T(Tool::Select),
        "Line" => T(Tool::Line),
        "Polyline" => T(Tool::Polyline),
        "Rectangle" => T(Tool::Rectangle),
        "Centre Rectangle" => T(Tool::RectangleCentre),
        "Circle" => T(Tool::Circle),
        "Arc" => T(Tool::Arc),
        "3-Point Arc" => T(Tool::ArcThreePoints),
        "Tangent Arc" => T(Tool::ArcTangent),
        "Point" => T(Tool::Point),
        "Slot" => T(Tool::Slot),
        "Overall Slot" => T(Tool::SlotOverall),
        "Centre-Point Slot" => T(Tool::SlotCentre),
        "3-Point Arc Slot" => T(Tool::SlotArcThreePoints),
        "Centre-Point Arc Slot" => T(Tool::SlotArcCentre),
        "Polygon" => T(Tool::Polygon),
        "Spline" => T(Tool::Spline),
        "Ellipse" => T(Tool::Ellipse),
        "Elliptic Arc" => T(Tool::EllipticArc),
        "Parabola" => T(Tool::Parabola),
        "Hyperbola" => T(Tool::Hyperbola),
        "Project Geometry" => T(Tool::Project),
        "Text" => T(Tool::Text),
        "Image" => T(Tool::Image),
        "Trim" => T(Tool::Trim),
        "Extend" => T(Tool::Extend),
        "Split" => T(Tool::Split),
        "Offset" => T(Tool::Offset),
        "Fillet" => T(Tool::Fillet),
        "Chamfer" => T(Tool::Chamfer),
        "Mirror" => T(Tool::Mirror),
        "Linear Pattern" => T(Tool::LinearPattern),
        "Circular Pattern" => T(Tool::CircularPattern),
        "Move" => T(Tool::Move),
        "Copy" => T(Tool::Copy),
        "Rotate" => T(Tool::Rotate),
        "Scale" => T(Tool::Scale),
        "Coincident" => C("coincident"),
        "Horizontal" => C("horizontal"),
        "Vertical" => C("vertical"),
        "Parallel" => C("parallel"),
        "Perpendicular" => C("perpendicular"),
        "Equal" => C("equal"),
        "Tangent" => C("tangent"),
        "Concentric" => C("concentric"),
        "Collinear" => C("collinear"),
        "Point On" => C("point_on"),
        "Midpoint" => C("midpoint"),
        "Symmetric" => C("symmetric"),
        "Grounded" => C("fix"),
        "Dimension" => C("dimension"),
        "Diameter" => C("diameter"),
        "Angle" => C("angle"),
        "Radius" => C("radius"),
        "Arc Length" => C("arc_length"),
        "Symmetric Dim" => C("distance_sym"),
        "Construction" => Button::Construction,
        "Snap to Grid" => Button::SnapToGrid,
        "Show Grid" => Button::ShowGrid,
        "Auto-constrain" => Button::AutoConstrain,
        "Free Colour" => Button::FreeColour,
        "Show Formulas" => Button::ShowFormulas,
        "Delete" => Button::Delete,
        "Finish Sketch" => Button::Finish,
        "Import DXF" => Button::ImportDxf,
        "Export DXF" => Button::ExportDxf,
        _ => return None,
    })
}

/// The label of the button of the Sketch tab that stands for this.
pub fn label_of(b: Button) -> Option<&'static str> {
    let groups = crate::ribbon::groups("Sketch");
    // the buttons of the strip, then those under the arrow of a large one (Parabola, Radius)
    let strip: Vec<&'static str> = groups
        .iter()
        .flat_map(|g| g.items.iter().map(|i| i.label))
        .collect();
    let dropped = groups
        .iter()
        .flat_map(|g| g.items.iter())
        .flat_map(|i| crate::ribbon::drops(i).iter().map(|e| e.0));
    strip
        .iter()
        .copied()
        .chain(dropped)
        .find(|l| button(l) == Some(b))
}

/// How a button of the Sketch tab looks for this sketch.
pub fn look_of(e: &SketchEdit, label: &str) -> Look {
    let Some(b) = button(label) else {
        return Look::default();
    };
    let mut look = Look::default();
    match b {
        // a button with an arrow is pressed in while one of the tools under it is in use (the
        // Rectangle button while Centre Rectangle draws), so the tab shows where the tool is
        Button::Tool(t) => {
            look.selected = e.tool == t
                || crate::ribbon::drop_down(label)
                    .iter()
                    .any(|(l, _)| button(l) == Some(Button::Tool(e.tool)));
        }
        // the Dimension tool can always be switched on: it picks what it measures itself. Like the
        // other buttons with an arrow it is pressed in while a tool under it is in use too
        Button::Constraint("dimension") => look.selected = e.dim.armed,
        // the own dimension tools can always be switched on: they pick what they measure
        Button::Constraint(k @ ("angle" | "radius" | "arc_length" | "distance_sym")) => {
            look.selected = e.dim.armed && e.dim.only == Some(k);
        }
        // a constraint button can be pressed first, and the objects clicked after: it is
        // pressed in while it waits for them
        Button::Constraint(kind) if crate::sketchedit::constraint_wants(kind).is_some() => {
            look.selected = e.constrain == Some(kind);
            look.enabled = e.view.is_some();
        }
        Button::Constraint(kind) => match e.constraint_fit(kind) {
            Some(Ok(_)) => {}
            Some(Err(why)) => {
                look.enabled = false;
                look.why_not = Some(why);
            }
            None => look.enabled = false,
        },
        Button::Construction => look.selected = e.construction,
        Button::SnapToGrid => look.selected = e.snap_grid,
        Button::ShowGrid => look.selected = e.show_grid,
        Button::AutoConstrain => look.selected = e.auto_constrain,
        Button::FreeColour => look.selected = e.free_colour,
        Button::ShowFormulas => look.selected = e.show_formulas,
        Button::ExportDxf => {
            look.enabled = false;
            look.why_not = Some(EXPORT_NOT_YET.to_owned());
        }
        Button::ImportDxf => look.selected = e.dxf_in.open,
        Button::Delete | Button::Finish => {}
    }
    look
}

impl Shell {
    /// Press a button of the Sketch tab.
    pub fn sketch_press(&mut self, label: &str) {
        let Some(b) = button(label) else {
            return;
        };
        self.note_last(crate::quickmenu::Last::Sketch(label.to_owned()));
        if b == Button::Finish {
            self.sketch_finish();
            return;
        }
        let Some(e) = &mut self.sketch else {
            return;
        };
        let said = match b {
            // with a text selected the Text button changes that text
            Button::Tool(Tool::Text) if e.selected_text().is_some() => {
                let id = e.selected_text().unwrap_or_default();
                e.choose(Tool::Select);
                e.text_edit(id);
                None
            }
            Button::Tool(t) => {
                e.choose(t);
                None
            }
            Button::Constraint("dimension") => e.press_dimension(),
            Button::Constraint(k @ ("angle" | "radius" | "arc_length" | "distance_sym")) => {
                e.press_dimension_kind(k)
            }
            Button::Constraint(kind) => e.press_constraint(kind),
            Button::Construction => {
                e.construction = !e.construction;
                None
            }
            Button::SnapToGrid => {
                e.snap_grid = !e.snap_grid;
                self.sketch_grid.0 = e.snap_grid;
                Some(format!(
                    "Snap to Grid is {}",
                    if e.snap_grid { "on" } else { "off" }
                ))
            }
            Button::ShowGrid => {
                e.show_grid = !e.show_grid;
                self.sketch_grid.1 = e.show_grid;
                Some(format!(
                    "The grid is {}",
                    if e.show_grid { "shown" } else { "hidden" }
                ))
            }
            Button::AutoConstrain => {
                e.auto_constrain = !e.auto_constrain;
                None
            }
            Button::FreeColour => {
                e.free_colour = !e.free_colour;
                self.sketch_free_colour = e.free_colour;
                Some(
                    if e.free_colour {
                        "Geometry that can still move is coloured"
                    } else {
                        "All geometry has one colour"
                    }
                    .to_owned(),
                )
            }
            Button::ShowFormulas => {
                e.show_formulas = !e.show_formulas;
                self.sketch_formulas = e.show_formulas;
                Some(
                    if e.show_formulas {
                        "Dimensions show their formula"
                    } else {
                        "Dimensions show only their number"
                    }
                    .to_owned(),
                )
            }
            Button::Delete => {
                e.delete_selected();
                None
            }
            Button::ImportDxf => {
                e.dxf_in.open = !e.dxf_in.open;
                None
            }
            Button::ExportDxf => Some(EXPORT_NOT_YET.to_owned()),
            Button::Finish => None,
        };
        if let Some(s) = said {
            self.status = s;
        }
    }

    /// How a button of the Sketch tab looks now.
    pub fn sketch_look(&self, label: &str) -> Look {
        match &self.sketch {
            Some(e) => look_of(e, label),
            None => Look::default(),
        }
    }

    /// How every button of a tab looks now: grey when a command cannot be given, pressed in when
    /// a sketch tool or option is on.
    pub fn ribbon_looks(&self, tab: &str) -> HashMap<&'static str, Look> {
        let groups = crate::ribbon::groups(tab);
        // in the Sketch tab the tools under the arrows too (Diameter is grey without a circle)
        let dropped = groups
            .iter()
            .flat_map(|g| g.items.iter())
            .filter(|_| tab == "Sketch")
            .flat_map(|i| crate::ribbon::drops(i).iter().map(|e| e.0));
        groups
            .iter()
            .flat_map(|g| g.items.iter().map(|i| i.label))
            .chain(dropped)
            .map(|l| {
                let look = if tab == "Sketch" {
                    self.sketch_look(l)
                } else {
                    let why = self.why_grey(l);
                    Look {
                        enabled: why.is_none(),
                        why_not: why,
                        ..Look::default()
                    }
                };
                (l, look)
            })
            .collect()
    }

    /// A press in the ribbon: the Sketch tab has its own buttons, the others are commands.
    pub fn ribbon_press(&mut self, tab: &str, label: &str) {
        if tab == "Sketch" {
            self.sketch_press(label);
        } else {
            self.run_command(label);
        }
    }

    /// A drawing or a cutting sheet brought to the front shows the Manage tab (its tools are
    /// there), not the 3D Model tab with buttons that cannot work on it. Only when the document
    /// in front (or its kind) changes, so a tab picked by hand stays. Called every frame.
    pub fn sync_document_tab(&mut self) {
        use sf_core::model::DocKind;
        let now = (self.active, self.kind_now());
        if self.ribbon_doc_seen == Some(now) {
            return;
        }
        self.ribbon_doc_seen = Some(now);
        if self.sketch.as_ref().is_some_and(|s| s.doc == self.active) {
            return;
        }
        if matches!(now.1, Some(DocKind::Drawing | DocKind::Cam)) {
            let tabs = crate::ribbon::tabs_now(false, false);
            if let Some(at) = tabs.iter().position(|t| *t == "Manage") {
                self.ribbon_tab = at;
            }
        }
    }

    /// While a sketch is open the ribbon shows the Sketch tab, and it goes back to the tab that
    /// was in front when the sketch is finished. Called every frame by the window.
    pub fn sync_sketch_tab(&mut self) {
        let sketching = !self.home && self.sketch.as_ref().is_some_and(|s| s.doc == self.active);
        let tabs = crate::ribbon::tabs_now(false, true);
        let at = tabs.iter().position(|t| *t == "Sketch").unwrap_or(0);
        match (sketching, self.ribbon_before_sketch) {
            (true, None) => {
                self.ribbon_before_sketch = Some(self.ribbon_tab);
                self.ribbon_tab = at;
            }
            (false, Some(before)) => {
                self.ribbon_before_sketch = None;
                if self.ribbon_tab == at {
                    self.ribbon_tab = before;
                }
            }
            _ => {}
        }
    }
}

const EXPORT_NOT_YET: &str = "A sketch cannot be saved as a DXF file yet.";
