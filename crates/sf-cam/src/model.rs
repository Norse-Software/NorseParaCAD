//! The CAM sheet as the file keeps it: a sheet of stock, a tool, and parts laid out on it.
//!
//! The parts are *referenced*, never copied: each keeps the path of its file, and every
//! rebuild reads that file again, finds the face lying on the sheet and makes the profile
//! afresh. Two things are remembered rather than worked out again, because working them out
//! again would throw away what the user decided: the cut face (a persistent reference, the same
//! way a fillet remembers an edge) and the layout (a part's place belongs to the placement, not
//! to the geometry).
//!
//! Read from the document's JSON and written back over it; what this version does not know is
//! kept on every level.

use std::collections::HashMap;

use serde_json::{Map, Value, json};
use sf_assembly::ComponentRef;
use sf_assembly::reading::{extra_of, finish, flag, float, int, text};
use sf_naming::ShapeRef;

/// The stock being cut from, in millimetres.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sheet {
    pub width: f64,
    pub height: f64,
    pub thickness: f64,
    /// Kept clear at the edges for clamps.
    pub margin: f64,
}

impl Sheet {
    /// The area the tool may work in: the sheet less the clamp margin on every side, as
    /// `(x0, y0, x1, y1)`.
    pub fn inner(&self) -> (f64, f64, f64, f64) {
        (
            self.margin,
            self.margin,
            self.width - self.margin,
            self.height - self.margin,
        )
    }
}

/// What is doing the cutting.
#[derive(Debug, Clone, PartialEq)]
pub struct Tool {
    pub diameter: f64,
    pub plunge: bool,
    pub name: String,
}

impl Tool {
    pub fn radius(&self) -> f64 {
        self.diameter * 0.5
    }

    pub fn label(&self) -> String {
        if self.name.is_empty() {
            format!("{} mm cutter", crate::format::g3(self.diameter))
        } else {
            self.name.clone()
        }
    }
}

/// Which face of a part is the one lying on the sheet.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CutFace {
    pub reference: Option<ShapeRef>,
    pub thickness: f64,
    pub flip: bool,
    /// The user picked it, so detection stays away.
    pub manual: bool,
    pub extra: Map<String, Value>,
}

impl CutFace {
    pub fn known(&self) -> bool {
        self.reference.is_some()
    }

    pub fn from_json(v: &Value) -> CutFace {
        let reference = v.get("ref").filter(|r| match r {
            Value::Object(o) => !o.is_empty(),
            Value::Null => false,
            _ => true,
        });
        CutFace {
            reference: reference.map(ShapeRef::from_json),
            thickness: float(v, "thickness", 0.0),
            flip: flag(v, "flip", false),
            manual: flag(v, "manual", false),
            extra: extra_of(v, &["ref", "thickness", "flip", "manual"]),
        }
    }

    pub fn to_json(&self) -> Value {
        let mut m = Map::new();
        m.insert(
            "ref".into(),
            self.reference
                .as_ref()
                .map_or(Value::Null, ShapeRef::to_json),
        );
        m.insert("thickness".into(), json!(self.thickness));
        m.insert("flip".into(), json!(self.flip));
        m.insert("manual".into(), json!(self.manual));
        finish(m, &self.extra)
    }
}

/// One part lying on the sheet.
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedPart {
    pub id: i64,
    pub reference: ComponentRef,
    pub name: String,
    /// Where the middle of the part goes, in millimetres.
    pub position: [f64; 2],
    /// Degrees.
    pub rotation: f64,
    pub mirror: bool,
    /// Moved by hand.
    pub manual: bool,
    /// Has ever been given a spot.
    pub laid_out: bool,
    pub suppressed: bool,
    pub cut_face: CutFace,
    /// Which side of each loop is cut: `outside` or `inside`, by the loop's key.
    pub sides: Vec<(String, String)>,
    pub extra: Map<String, Value>,
}

impl PlacedPart {
    /// What it is called to a person: its name, else its label, else its file.
    pub fn label(&self) -> String {
        [&self.name, &self.reference.label, &self.reference.name]
            .into_iter()
            .find(|s| !s.is_empty())
            .cloned()
            .unwrap_or_else(|| "Part".to_owned())
    }

    pub fn side_for(&self, key: &str, default: &str) -> String {
        self.sides
            .iter()
            .find(|(k, _)| k == key)
            .map_or_else(|| default.to_owned(), |(_, v)| v.clone())
    }

    pub fn set_side(&mut self, key: &str, side: &str) {
        match self.sides.iter_mut().find(|(k, _)| k == key) {
            Some(slot) => slot.1 = side.to_owned(),
            None => self.sides.push((key.to_owned(), side.to_owned())),
        }
    }

    pub fn from_json(v: &Value) -> PlacedPart {
        let mut position = [0.0, 0.0];
        if let Some(a) = v.get("position").and_then(Value::as_array) {
            for (slot, x) in position.iter_mut().zip(a) {
                *slot = x.as_f64().unwrap_or(0.0);
            }
        }
        let sides = v
            .get("sides")
            .and_then(Value::as_object)
            .map(|o| {
                o.iter()
                    .map(|(k, x)| (k.clone(), sf_core::params::py_str(x)))
                    .collect()
            })
            .unwrap_or_default();
        PlacedPart {
            id: int(v, "id", 0),
            reference: ComponentRef::from_json(v.get("ref").unwrap_or(&Value::Null)),
            name: text(v, "name", ""),
            position,
            rotation: float(v, "rotation", 0.0),
            mirror: flag(v, "mirror", false),
            manual: flag(v, "manual", false),
            laid_out: flag(v, "laid_out", true),
            suppressed: flag(v, "suppressed", false),
            cut_face: CutFace::from_json(v.get("cut_face").unwrap_or(&Value::Null)),
            sides,
            extra: extra_of(
                v,
                &[
                    "id",
                    "name",
                    "ref",
                    "position",
                    "rotation",
                    "mirror",
                    "manual",
                    "laid_out",
                    "suppressed",
                    "cut_face",
                    "sides",
                ],
            ),
        }
    }

    pub fn to_json(&self) -> Value {
        let mut m = Map::new();
        m.insert("id".into(), json!(self.id));
        m.insert("name".into(), json!(self.name));
        m.insert("ref".into(), self.reference.to_json());
        m.insert("position".into(), json!(self.position));
        m.insert("rotation".into(), json!(self.rotation));
        m.insert("mirror".into(), json!(self.mirror));
        m.insert("manual".into(), json!(self.manual));
        m.insert("laid_out".into(), json!(self.laid_out));
        m.insert("suppressed".into(), json!(self.suppressed));
        m.insert("cut_face".into(), self.cut_face.to_json());
        m.insert(
            "sides".into(),
            Value::Object(
                self.sides
                    .iter()
                    .map(|(k, v)| (k.clone(), json!(v)))
                    .collect(),
            ),
        );
        finish(m, &self.extra)
    }
}

fn number(expression: &str, scope: &HashMap<String, f64>, default: f64) -> f64 {
    sf_core::expr::evaluate(expression, scope).unwrap_or(default)
}

/// A sheet of stock with parts laid out on it, ready to cut.
#[derive(Debug, Clone, PartialEq)]
pub struct Cam {
    pub parts: Vec<PlacedPart>,
    // everything the operator sets is an expression, so the parameter table drives a sheet
    // the way it drives a part
    pub sheet_width: String,
    pub sheet_height: String,
    pub sheet_thickness: String,
    pub margin: String,
    pub tool_diameter: String,
    pub tool_name: String,
    pub tool_plunge: bool,
    pub lead_length: String,
    /// What the file kept for `sheet`, `tool` and the document, beyond what is known.
    sheet_extra: Map<String, Value>,
    tool_extra: Map<String, Value>,
    next_id: i64,
}

impl Default for Cam {
    fn default() -> Self {
        Cam::new()
    }
}

impl Cam {
    pub fn new() -> Cam {
        Cam {
            parts: Vec::new(),
            sheet_width: "1500".into(),
            sheet_height: "3000".into(),
            sheet_thickness: "3".into(),
            margin: "15".into(),
            tool_diameter: "6".into(),
            tool_name: String::new(),
            tool_plunge: true,
            lead_length: "0".into(),
            sheet_extra: Map::new(),
            tool_extra: Map::new(),
            next_id: 1,
        }
    }

    pub fn new_id(&mut self) -> i64 {
        let i = self.next_id;
        self.next_id += 1;
        i
    }

    /// `Base:1`, `Base:2` and so on: the first free number for that base.
    pub fn unique_name(&self, base: &str) -> String {
        let mut i = 1;
        while self.parts.iter().any(|p| p.name == format!("{base}:{i}")) {
            i += 1;
        }
        format!("{base}:{i}")
    }

    /// The sheet, its numbers worked out over the parameters; one that does not evaluate is the
    /// stand-in size.
    pub fn stock(&self, scope: &HashMap<String, f64>) -> Sheet {
        Sheet {
            width: number(&self.sheet_width, scope, 1500.0),
            height: number(&self.sheet_height, scope, 3000.0),
            thickness: number(&self.sheet_thickness, scope, 3.0),
            margin: number(&self.margin, scope, 15.0),
        }
    }

    pub fn tool(&self, scope: &HashMap<String, f64>) -> Tool {
        Tool {
            diameter: number(&self.tool_diameter, scope, 6.0),
            plunge: self.tool_plunge,
            name: self.tool_name.clone(),
        }
    }

    pub fn leads(&self, scope: &HashMap<String, f64>) -> f64 {
        number(&self.lead_length, scope, 0.0).max(0.0)
    }

    pub fn part(&self, id: i64) -> Option<&PlacedPart> {
        self.parts.iter().find(|p| p.id == id)
    }

    pub fn active(&self) -> Vec<&PlacedPart> {
        self.parts.iter().filter(|p| !p.suppressed).collect()
    }

    /// The referenced files, in order.
    pub fn components(&self) -> Vec<&ComponentRef> {
        self.parts.iter().map(|p| &p.reference).collect()
    }

    /// Read the sheet from a document's model.
    pub fn from_model(model: &Map<String, Value>) -> Cam {
        let mut c = Cam::new();
        let stock = model.get("sheet").cloned().unwrap_or(Value::Null);
        c.sheet_width = text(&stock, "width", "1500");
        c.sheet_height = text(&stock, "height", "3000");
        c.sheet_thickness = text(&stock, "thickness", "3");
        c.margin = text(&stock, "margin", "15");
        c.sheet_extra = extra_of(&stock, &["width", "height", "thickness", "margin"]);
        let tool = model.get("tool").cloned().unwrap_or(Value::Null);
        c.tool_diameter = text(&tool, "diameter", "6");
        c.tool_name = text(&tool, "name", "");
        c.tool_plunge = flag(&tool, "plunge", true);
        c.lead_length = text(&tool, "lead_length", "0");
        c.tool_extra = extra_of(&tool, &["diameter", "name", "plunge", "lead_length"]);

        c.parts = model
            .get("parts")
            .and_then(Value::as_array)
            .map(|l| l.iter().map(PlacedPart::from_json).collect())
            .unwrap_or_default();
        for i in 0..c.parts.len() {
            if c.parts[i].name.is_empty() {
                let r = &c.parts[i].reference;
                let stem = match r.name.rfind('.') {
                    Some(k) if k > 0 => r.name[..k].to_owned(),
                    _ => r.name.clone(),
                };
                let base = if !r.label.is_empty() {
                    r.label.clone()
                } else if !stem.is_empty() {
                    stem
                } else {
                    "Part".to_owned()
                };
                c.parts[i].name = c.unique_name(&base);
            }
        }
        let known = c.parts.iter().map(|p| p.id).max();
        let stored = model
            .get("next_id")
            .map_or(1, |v| int(&json!({"x": v}), "x", 1));
        c.next_id = stored.max(known.map_or(1, |m| m + 1));
        for i in 0..c.parts.len() {
            if c.parts[i].id == 0 {
                c.parts[i].id = c.new_id();
            }
        }
        c
    }

    /// Write the sheet into a model, over what is there: units, parameters, material and
    /// whatever a newer version added are left alone.
    pub fn write_into(&self, model: &mut Map<String, Value>) {
        model.insert("next_id".into(), json!(self.next_id));
        let mut sheet = Map::new();
        sheet.insert("width".into(), json!(self.sheet_width));
        sheet.insert("height".into(), json!(self.sheet_height));
        sheet.insert("thickness".into(), json!(self.sheet_thickness));
        sheet.insert("margin".into(), json!(self.margin));
        model.insert("sheet".into(), finish(sheet, &self.sheet_extra));
        let mut tool = Map::new();
        tool.insert("diameter".into(), json!(self.tool_diameter));
        tool.insert("name".into(), json!(self.tool_name));
        tool.insert("plunge".into(), json!(self.tool_plunge));
        tool.insert("lead_length".into(), json!(self.lead_length));
        model.insert("tool".into(), finish(tool, &self.tool_extra));
        model.insert(
            "parts".into(),
            Value::Array(self.parts.iter().map(PlacedPart::to_json).collect()),
        );
        // the plain reference list, so anything that only wants to know what the file
        // depends on can read it without the rest
        model.insert(
            "components".into(),
            Value::Array(self.parts.iter().map(|p| p.reference.to_json()).collect()),
        );
    }
}
