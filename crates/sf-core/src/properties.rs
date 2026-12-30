//! Document properties: the standard ones a part or assembly has (title, part number,
//! description, revision, author, project, vendor, material, mass, cost ...) and the ones a person
//! adds, each with a type (text, number, date, yes/no), a value, a unit for numbers and, when
//! wanted, an expression that reads parameters, other properties and the model's own mass,
//! volume and area.
//!
//! # Public API (for the title block, the parts list, the catalogue)
//!
//! ```ignore
//! use sf_core::properties::{Properties, Measures};
//! let props = Properties::of_document(&doc)           // parameters and material from the document
//!     .with_measures(Measures { mass_kg: Some(1.2), ..Default::default() }); // what the kernel measured
//! props.get("PartNumber");                            // Option<PropValue>: text, number, unit, error
//! props.text("Mass");                                 // "1.2 kg" (empty when unknown)
//! props.resolve("{PartNumber}-{Revision}");           // a template or a number expression
//! props.resolve_all();                                // every property, resolved, in order
//! let mut p = Properties::from_model(&doc.model);
//! p.set(Property::number("Cost", "12.5", "EUR"))?;    // or Property::text / date / yes_no
//! p.write_to(&mut doc.model);                         // stores it (see "In the file")
//! ```
//!
//! # In the file
//!
//! A document keeps its properties where it always did: `model.properties`, an object of name
//! to text. That text is what a person reads (`1.5 kg`, `2026-12-20`, `Yes`); for a property with
//! an expression it is the last result, so older readers of the file still see a sensible value.
//! What a plain text cannot say is kept beside it in `model.property_defs`, name to
//! `{"type": "number", "unit": "kg", "expression": "Volume * 7.85e-6"}`, only for properties
//! that are not plain text. A file without `property_defs` (every file written before December
//! 2026) therefore reads as it did: every property is text.
//!
//! # Expressions
//!
//! * number and yes/no: an arithmetic expression (the same language as parameters) over the
//!   parameters (millimetres and degrees), the number properties (in their base unit: millimetres,
//!   kilograms, square and cubic millimetres) and `Mass` (kg), `Volume` (mm³), `Area` (mm²) of the
//!   model. A parameter wins over a property of the same name. The result is in the base unit and
//!   is shown in the property's unit; yes/no is Yes when the result is not 0.
//! * text: a template; every `{...}` is replaced by the property of that name (its shown text),
//!   or else by the number the expression inside gives (`{width * 2}`).
//! * date: no expression; the value is `YYYY-MM-DD`.

use std::collections::HashMap;
use std::fmt;

use indexmap::IndexMap;
use serde_json::{Map, Value, json};

use crate::expr;
use crate::model::Document;
use crate::params::{ParameterTable, py_str};

/// Where the shown texts are kept in a model.
pub const PROPERTIES_KEY: &str = "properties";
/// Where the types, units and expressions are kept in a model.
pub const DEFS_KEY: &str = "property_defs";

/// The longest name and value a property can have.
pub const MAX_NAME: usize = 40;
pub const MAX_VALUE: usize = 500;

/// What kind of value a property holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PropertyType {
    Text,
    Number,
    Date,
    YesNo,
}

impl PropertyType {
    pub const ALL: [PropertyType; 4] = [Self::Text, Self::Number, Self::Date, Self::YesNo];

    /// The name in files and commands: `text`, `number`, `date`, `yes_no`.
    pub fn key(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Number => "number",
            Self::Date => "date",
            Self::YesNo => "yes_no",
        }
    }

    /// What a person reads in a list.
    pub fn label(self) -> &'static str {
        match self {
            Self::Text => "Text",
            Self::Number => "Number",
            Self::Date => "Date",
            Self::YesNo => "Yes/No",
        }
    }

    pub fn parse(text: &str) -> Option<PropertyType> {
        match text.trim().to_ascii_lowercase().as_str() {
            "text" | "string" => Some(Self::Text),
            "number" | "num" => Some(Self::Number),
            "date" => Some(Self::Date),
            "yes_no" | "yesno" | "yes/no" | "bool" | "boolean" => Some(Self::YesNo),
            _ => None,
        }
    }
}

/// A standard property: always listed (empty until filled), with the type it has unless the
/// document says otherwise.
pub struct Standard {
    pub name: &'static str,
    pub kind: PropertyType,
    pub unit: &'static str,
    /// Filled from the model when the document has not set it (Material, Mass).
    pub from_model: bool,
}

/// The standard document properties, in the order a list shows them.
pub const STANDARD: [Standard; 11] = [
    std("Title", PropertyType::Text, ""),
    std("PartNumber", PropertyType::Text, ""),
    std("Description", PropertyType::Text, ""),
    std("Revision", PropertyType::Text, ""),
    std("Author", PropertyType::Text, ""),
    std("Designer", PropertyType::Text, ""),
    std("Project", PropertyType::Text, ""),
    std("Vendor", PropertyType::Text, ""),
    Standard {
        name: "Material",
        kind: PropertyType::Text,
        unit: "",
        from_model: true,
    },
    Standard {
        name: "Mass",
        kind: PropertyType::Number,
        unit: "kg",
        from_model: true,
    },
    std("Cost", PropertyType::Number, ""),
];

const fn std(name: &'static str, kind: PropertyType, unit: &'static str) -> Standard {
    Standard {
        name,
        kind,
        unit,
        from_model: false,
    }
}

/// The standard property of this name, if it is one.
pub fn standard(name: &str) -> Option<&'static Standard> {
    STANDARD.iter().find(|s| s.name == name)
}

/// What a unit measures. A unit nobody knows (`EUR`, `pcs`) is a label: the number is shown
/// with it and never converted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dimension {
    Plain,
    Length,
    Mass,
    Area,
    Volume,
    Label,
}

/// The known units: name, what they measure, and how many base units (mm, kg, mm², mm³) one is.
pub const UNITS: [(&str, Dimension, f64); 18] = [
    ("mm", Dimension::Length, 1.0),
    ("cm", Dimension::Length, 10.0),
    ("m", Dimension::Length, 1000.0),
    ("in", Dimension::Length, 25.4),
    ("ft", Dimension::Length, 304.8),
    ("g", Dimension::Mass, 0.001),
    ("kg", Dimension::Mass, 1.0),
    ("t", Dimension::Mass, 1000.0),
    ("lb", Dimension::Mass, 0.453_592_37),
    ("mm²", Dimension::Area, 1.0),
    ("cm²", Dimension::Area, 100.0),
    ("m²", Dimension::Area, 1e6),
    ("in²", Dimension::Area, 645.16),
    ("mm³", Dimension::Volume, 1.0),
    ("cm³", Dimension::Volume, 1000.0),
    ("m³", Dimension::Volume, 1e9),
    ("in³", Dimension::Volume, 16_387.064),
    ("l", Dimension::Volume, 1e6),
];

/// What `unit` measures and its size in base units (`(Plain, 1)` for no unit, `(Label, 1)` for
/// one that is not known). `mm2` and `cm3` are read as `mm²` and `cm³`.
pub fn unit_info(unit: &str) -> (Dimension, f64) {
    let u = unit.trim();
    if u.is_empty() {
        return (Dimension::Plain, 1.0);
    }
    let u = u.replace('2', "²").replace('3', "³");
    UNITS
        .iter()
        .find(|(n, _, _)| *n == u.as_str())
        .map_or((Dimension::Label, 1.0), |(_, d, f)| (*d, *f))
}

/// A property as the document keeps it.
#[derive(Debug, Clone, PartialEq)]
pub struct Property {
    /// Letters, digits and underscores, starting with a letter, at most [`MAX_NAME`].
    pub name: String,
    pub kind: PropertyType,
    /// What was typed: the text, the number (in `unit`), `YYYY-MM-DD`, `Yes`/`No`. Ignored when
    /// there is an expression.
    pub value: String,
    /// An expression, or empty (see the module's notes).
    pub expression: String,
    /// The unit of a number: one of [`UNITS`], any label (`EUR`), or empty.
    pub unit: String,
}

impl Property {
    pub fn new(name: &str, kind: PropertyType, value: &str) -> Property {
        Property {
            name: name.to_owned(),
            kind,
            value: value.to_owned(),
            expression: String::new(),
            unit: String::new(),
        }
    }

    pub fn text(name: &str, value: &str) -> Property {
        Self::new(name, PropertyType::Text, value)
    }

    pub fn number(name: &str, value: &str, unit: &str) -> Property {
        Property {
            unit: unit.to_owned(),
            ..Self::new(name, PropertyType::Number, value)
        }
    }

    pub fn date(name: &str, value: &str) -> Property {
        Self::new(name, PropertyType::Date, value)
    }

    pub fn yes_no(name: &str, yes: bool) -> Property {
        Self::new(name, PropertyType::YesNo, if yes { "Yes" } else { "No" })
    }

    /// The same property, worked out from `expression` instead of a typed value.
    pub fn with_expression(mut self, expression: &str) -> Property {
        self.expression = expression.trim().to_owned();
        self
    }

    pub fn has_expression(&self) -> bool {
        !self.expression.is_empty()
    }

    /// Whether the file needs a `property_defs` entry for it (anything but plain typed text).
    fn needs_def(&self) -> bool {
        self.kind != PropertyType::Text || self.has_expression()
    }
}

/// Why a property cannot be set.
#[derive(Debug, Clone, PartialEq)]
pub struct PropError(pub String);

impl fmt::Display for PropError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for PropError {}

fn bad<T>(text: impl Into<String>) -> Result<T, PropError> {
    Err(PropError(text.into()))
}

/// Whether `name` can be a property's name.
pub fn valid_name(name: &str) -> bool {
    name.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
        && crate::params::is_identifier(name)
        && name.len() <= MAX_NAME
}

/// What the model measured, for `Mass`, `Volume` and `Area`. Unknown values stay `None`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Measures {
    pub mass_kg: Option<f64>,
    pub volume_mm3: Option<f64>,
    pub area_mm2: Option<f64>,
}

/// A property worked out.
#[derive(Debug, Clone, PartialEq)]
pub struct PropValue {
    pub name: String,
    pub kind: PropertyType,
    /// What a person reads: `Bracket`, `1.25 kg`, `2026-12-20`, `Yes`. Empty when unknown or
    /// failed.
    pub text: String,
    /// The number in the property's unit (numbers; 1 or 0 for yes/no).
    pub number: Option<f64>,
    /// The number in the base unit of its dimension (mm, kg, mm², mm³), what expressions see.
    pub base: Option<f64>,
    pub unit: String,
    /// Why it could not be worked out, or empty.
    pub error: String,
    /// Not set in the document: taken from the model (Material, Mass) or an empty standard one.
    pub from_model: bool,
    /// One of [`STANDARD`].
    pub standard: bool,
    pub expression: String,
}

impl PropValue {
    pub fn to_json(&self) -> Value {
        json!({
            "key": self.name, "name": self.name, "type": self.kind.key(), "value": self.text,
            "number": self.number, "unit": self.unit, "expression": self.expression,
            "error": self.error, "from_model": self.from_model, "standard": self.standard,
        })
    }
}

/// A document's properties, ready to be read (with what they can see) and changed.
#[derive(Debug, Clone, Default)]
pub struct Properties {
    list: IndexMap<String, Property>,
    params: HashMap<String, f64>,
    material: String,
    measures: Measures,
}

impl Properties {
    /// The properties stored in a model (no parameters, material or measures: see
    /// [`Properties::of_document`]).
    pub fn from_model(model: &Map<String, Value>) -> Properties {
        let texts = model.get(PROPERTIES_KEY).and_then(Value::as_object);
        let defs = model.get(DEFS_KEY).and_then(Value::as_object);
        let mut list = IndexMap::new();
        for (name, v) in texts.into_iter().flatten() {
            let shown = match v {
                Value::Null => String::new(),
                other => py_str(other),
            };
            let def = defs.and_then(|d| d.get(name)).and_then(Value::as_object);
            let field = |k: &str| {
                def.and_then(|d| d.get(k))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned()
            };
            let kind = PropertyType::parse(&field("type")).unwrap_or(PropertyType::Text);
            let unit = field("unit");
            let value = if kind == PropertyType::Number {
                strip_unit(&shown, &unit)
            } else {
                shown
            };
            list.insert(
                name.clone(),
                Property {
                    name: name.clone(),
                    kind,
                    value,
                    expression: field("expression"),
                    unit,
                },
            );
        }
        let material = model
            .get("material")
            .map(py_str)
            .filter(|m| !m.is_empty() && m != "Generic" && m != "None")
            .unwrap_or_default();
        Properties {
            list,
            material,
            ..Properties::default()
        }
    }

    /// The properties of a document, with its parameters and material to read from.
    pub fn of_document(doc: &Document) -> Properties {
        Self::from_model(&doc.model).with_parameters(&doc.parameters())
    }

    /// Let expressions read these parameters.
    pub fn with_parameters(mut self, table: &ParameterTable) -> Properties {
        self.params = table.scope();
        self
    }

    /// What the model measured (mass, volume, area).
    pub fn with_measures(mut self, measures: Measures) -> Properties {
        self.measures = measures;
        self
    }

    pub fn measures(&self) -> Measures {
        self.measures
    }

    /// The properties the document has set, in order.
    pub fn iter(&self) -> impl Iterator<Item = &Property> {
        self.list.values()
    }

    pub fn names(&self) -> Vec<String> {
        self.list.keys().cloned().collect()
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    /// The property as the document keeps it (not worked out).
    pub fn property(&self, name: &str) -> Option<&Property> {
        self.list.get(name)
    }

    /// Set (add or change) a property after checking it: a valid name, a value that fits the
    /// type, a known unit dimension for the expression, no loop through other properties.
    pub fn set(&mut self, mut p: Property) -> Result<(), PropError> {
        if !valid_name(&p.name) {
            return bad(format!(
                "`{}` is not a valid property name: letters, digits and underscores, starting with a letter, at most {MAX_NAME} characters.",
                p.name
            ));
        }
        p.value = p.value.trim().to_owned();
        p.unit = p.unit.trim().to_owned();
        if p.value.chars().count() > MAX_VALUE || p.expression.chars().count() > MAX_VALUE {
            return bad(format!(
                "A property value is at most {MAX_VALUE} characters."
            ));
        }
        if p.kind != PropertyType::Number && !p.unit.is_empty() {
            return bad("Only a number property has a unit.");
        }
        if p.has_expression() {
            if p.kind == PropertyType::Date {
                return bad("A date property takes a date (YYYY-MM-DD), not an expression.");
            }
            p.value.clear();
        } else {
            match p.kind {
                PropertyType::Text => {}
                PropertyType::Number => {
                    if !p.value.is_empty() {
                        let n = parse_number(&p.value, &p.unit).ok_or_else(|| {
                            PropError(format!(
                                "`{}` is not a number{}.",
                                p.value,
                                if p.unit.is_empty() {
                                    String::new()
                                } else {
                                    format!(" in {}", p.unit)
                                }
                            ))
                        })?;
                        p.value = plain(n);
                    }
                }
                PropertyType::Date => {
                    if !p.value.is_empty() && !valid_date(&p.value) {
                        return bad(format!(
                            "`{}` is not a date: write it as YYYY-MM-DD, for example 2026-12-20.",
                            p.value
                        ));
                    }
                }
                PropertyType::YesNo => {
                    let yes = parse_yes_no(&p.value)
                        .ok_or_else(|| PropError(format!("`{}` is not yes or no.", p.value)))?;
                    p.value = if yes { "Yes" } else { "No" }.to_owned();
                }
            }
        }
        let old = self.list.insert(p.name.clone(), p.clone());
        let v = self.get(&p.name).unwrap_or_else(|| unreachable_value(&p));
        if v.error.contains("refers to itself") {
            // put back what was there: a loop is never stored
            match old {
                Some(o) => {
                    self.list.insert(p.name.clone(), o);
                }
                None => {
                    self.list.shift_remove(&p.name);
                }
            }
            return bad(v.error);
        }
        Ok(())
    }

    /// Remove a property; what it was, if it was there.
    pub fn remove(&mut self, name: &str) -> Option<Property> {
        self.list.shift_remove(name)
    }

    /// A property worked out: the document's own, or a standard one (Material and Mass come
    /// from the model when the document has not set them; other standard ones are empty).
    /// `None` for a name that is neither.
    pub fn get(&self, name: &str) -> Option<PropValue> {
        self.value_of(name, &mut Vec::new())
    }

    /// The text a person reads for a property (empty when unknown or failed).
    pub fn text(&self, name: &str) -> String {
        self.get(name).map(|v| v.text).unwrap_or_default()
    }

    /// Every property worked out: the standard ones first (in [`STANDARD`] order), then the
    /// document's others in the order they were added.
    pub fn resolve_all(&self) -> Vec<PropValue> {
        let mut out: Vec<PropValue> = STANDARD.iter().filter_map(|s| self.get(s.name)).collect();
        for name in self.list.keys() {
            if standard(name).is_none()
                && let Some(v) = self.get(name)
            {
                out.push(v);
            }
        }
        out
    }

    /// Work out an expression in the properties' world: a template when it has `{...}` in it
    /// (the shown text), else a number expression (the number, plainly written). For a title
    /// block field such as `{PartNumber} rev {Revision}`.
    pub fn resolve(&self, expression: &str) -> Result<String, PropError> {
        if expression.contains('{') {
            self.template(expression, &mut Vec::new())
        } else {
            self.number_expr(expression, &mut Vec::new()).map(plain)
        }
    }

    /// A number expression in base units (mm, kg, mm², mm³).
    pub fn evaluate(&self, expression: &str) -> Result<f64, PropError> {
        self.number_expr(expression, &mut Vec::new())
    }

    /// Store the properties in a model: the shown texts in `properties` and, only for those
    /// that need it, the type, unit and expression in `property_defs`. Empty lists remove the
    /// keys. Other keys of the model are not touched.
    pub fn write_to(&self, model: &mut Map<String, Value>) {
        let mut texts = Map::new();
        let mut defs = Map::new();
        for p in self.list.values() {
            let shown = if p.has_expression() || p.kind == PropertyType::Number {
                self.get(&p.name).map(|v| v.text).unwrap_or_default()
            } else {
                p.value.clone()
            };
            texts.insert(p.name.clone(), Value::String(shown));
            if p.needs_def() {
                let mut d = Map::new();
                d.insert("type".into(), json!(p.kind.key()));
                if !p.unit.is_empty() {
                    d.insert("unit".into(), json!(p.unit));
                }
                if p.has_expression() {
                    d.insert("expression".into(), json!(p.expression));
                }
                defs.insert(p.name.clone(), Value::Object(d));
            }
        }
        if texts.is_empty() {
            model.remove(PROPERTIES_KEY);
        } else {
            model.insert(PROPERTIES_KEY.into(), Value::Object(texts));
        }
        if defs.is_empty() {
            model.remove(DEFS_KEY);
        } else {
            model.insert(DEFS_KEY.into(), Value::Object(defs));
        }
    }

    /// The shown text of every property the document has set, by name: what a title block's
    /// `Model.<name>` or a parts list column reads.
    pub fn texts(&self) -> IndexMap<String, String> {
        self.list
            .keys()
            .map(|k| (k.clone(), self.text(k)))
            .collect()
    }

    // ------------------------------------------------------------------ working out

    fn value_of(&self, name: &str, stack: &mut Vec<String>) -> Option<PropValue> {
        let std = standard(name);
        let Some(p) = self.list.get(name) else {
            let s = std?;
            let mut v = blank(s.name, s.kind, s.unit, true);
            v.from_model = true;
            match s.name {
                "Material" => v.text = self.material.clone(),
                "Mass" => {
                    if let Some(kg) = self.measures.mass_kg {
                        fill_number(&mut v, kg);
                    }
                }
                _ => {}
            }
            return Some(v);
        };
        let mut v = blank(&p.name, p.kind, &p.unit, std.is_some());
        v.expression = p.expression.clone();
        if stack.iter().any(|n| n == name) {
            v.error = format!("`{name}` refers to itself.");
            return Some(v);
        }
        stack.push(name.to_owned());
        let worked = self.work_out(p, &mut v, stack);
        stack.pop();
        if let Err(e) = worked {
            v.error = e.0;
            v.text.clear();
            v.number = None;
            v.base = None;
        }
        Some(v)
    }

    fn work_out(
        &self,
        p: &Property,
        v: &mut PropValue,
        stack: &mut Vec<String>,
    ) -> Result<(), PropError> {
        match (p.kind, p.has_expression()) {
            (PropertyType::Text, false) | (PropertyType::Date, _) => v.text = p.value.clone(),
            (PropertyType::Text, true) => v.text = self.template(&p.expression, stack)?,
            (PropertyType::Number, false) => {
                if !p.value.is_empty() {
                    let n = parse_number(&p.value, &p.unit)
                        .ok_or_else(|| PropError(format!("`{}` is not a number.", p.value)))?;
                    let (_, f) = unit_info(&p.unit);
                    fill_number(v, n * f);
                }
            }
            (PropertyType::Number, true) => {
                let base = self.number_expr(&p.expression, stack)?;
                fill_number(v, base);
            }
            (PropertyType::YesNo, has_expr) => {
                let yes = if has_expr {
                    self.number_expr(&p.expression, stack)? != 0.0
                } else {
                    parse_yes_no(&p.value).unwrap_or(false)
                };
                v.text = if yes { "Yes" } else { "No" }.to_owned();
                v.number = Some(f64::from(u8::from(yes)));
                v.base = v.number;
            }
        }
        Ok(())
    }

    fn number_expr(&self, expression: &str, stack: &mut Vec<String>) -> Result<f64, PropError> {
        let mut scope = self.params.clone();
        for (n, x) in [
            ("Mass", self.measures.mass_kg),
            ("Volume", self.measures.volume_mm3),
            ("Area", self.measures.area_mm2),
        ] {
            if let Some(x) = x {
                scope.entry(n.to_owned()).or_insert(x);
            }
        }
        for name in expr::referenced_names(expression) {
            if self.params.contains_key(&name) {
                continue;
            }
            let Some(v) = self.value_of(&name, stack) else {
                continue;
            };
            if !v.error.is_empty() {
                return bad(v.error);
            }
            match v.base {
                Some(b) => {
                    scope.insert(name, b);
                }
                None if v.kind == PropertyType::Number || v.kind == PropertyType::YesNo => {
                    return bad(format!("`{name}` has no value yet."));
                }
                None => {
                    return bad(format!(
                        "`{name}` is a {} property, not a number.",
                        v.kind.label().to_lowercase()
                    ));
                }
            }
        }
        expr::evaluate_lists(expression, &scope).map_err(|e| PropError(e.0))
    }

    fn template(&self, text: &str, stack: &mut Vec<String>) -> Result<String, PropError> {
        let mut out = String::new();
        let mut rest = text;
        while let Some(open) = rest.find('{') {
            out.push_str(&rest[..open]);
            let after = &rest[open + 1..];
            let Some(close) = after.find('}') else {
                return bad("A `{` in the text has no `}` after it.");
            };
            let inner = after[..close].trim();
            let piece = if valid_name(inner) && !self.params.contains_key(inner) {
                match self.value_of(inner, stack) {
                    Some(v) if !v.error.is_empty() => return bad(v.error),
                    Some(v) => v.text,
                    None => self.number_expr(inner, stack).map(plain)?,
                }
            } else {
                self.number_expr(inner, stack).map(plain)?
            };
            out.push_str(&piece);
            rest = &after[close + 1..];
        }
        out.push_str(rest);
        Ok(out)
    }
}

fn unreachable_value(p: &Property) -> PropValue {
    blank(&p.name, p.kind, &p.unit, false)
}

fn blank(name: &str, kind: PropertyType, unit: &str, standard: bool) -> PropValue {
    PropValue {
        name: name.to_owned(),
        kind,
        text: String::new(),
        number: None,
        base: None,
        unit: unit.to_owned(),
        error: String::new(),
        from_model: false,
        standard,
        expression: String::new(),
    }
}

/// Give a number value its base, its number in the property's unit and its text.
fn fill_number(v: &mut PropValue, base: f64) {
    let (_, f) = unit_info(&v.unit);
    let n = base / f;
    v.base = Some(base);
    v.number = Some(n);
    v.text = if v.unit.is_empty() {
        plain(n)
    } else {
        format!("{} {}", plain(n), v.unit)
    };
}

/// A number written plainly: six significant digits, no zeros at the end (`1.25`, `1500`,
/// `0.000125`).
pub fn plain(x: f64) -> String {
    if !x.is_finite() {
        return "?".to_owned();
    }
    if x == 0.0 {
        return "0".to_owned();
    }
    let mag = x.abs().log10().floor() as i32;
    let decimals = usize::try_from((5 - mag).max(0)).unwrap_or(0);
    if !(-5..15).contains(&mag) {
        return format!("{x:e}");
    }
    let s = format!("{x:.decimals$}");
    let s = if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        s
    };
    if s == "-0" { "0".to_owned() } else { s }
}

/// Read a typed number in `unit`: `1.5`, `1,5`, `1.5 kg`, or with another unit of the same kind
/// (`500 g` for a kg property gives 0.5). `None` when it is not a number.
pub fn parse_number(text: &str, unit: &str) -> Option<f64> {
    let t = text.trim();
    let end = t
        .char_indices()
        .find(|&(i, c)| {
            !(c.is_ascii_digit()
                || c == '.'
                || c == ','
                || ((c == '-' || c == '+') && (i == 0 || t[..i].ends_with(['e', 'E'])))
                || ((c == 'e' || c == 'E') && i > 0))
        })
        .map_or(t.len(), |(i, _)| i);
    let x: f64 = t[..end].replace(',', ".").parse().ok()?;
    if !x.is_finite() {
        return None;
    }
    let rest = t[end..].trim();
    if rest.is_empty() || rest == unit.trim() {
        return Some(x);
    }
    let (want, f_want) = unit_info(unit);
    let (have, f_have) = unit_info(rest);
    (want == have && !matches!(want, Dimension::Plain | Dimension::Label))
        .then_some(x * f_have / f_want)
}

/// The number part of a shown text (`1.5 kg` with unit `kg` gives `1.5`); the text itself when
/// it does not end in the unit.
fn strip_unit(shown: &str, unit: &str) -> String {
    let t = shown.trim();
    let u = unit.trim();
    if !u.is_empty()
        && let Some(n) = t.strip_suffix(u)
    {
        return n.trim().to_owned();
    }
    t.to_owned()
}

/// `yes`, `no`, `true`, `false`, `1`, `0` (any case); `None` for anything else.
pub fn parse_yes_no(text: &str) -> Option<bool> {
    match text.trim().to_ascii_lowercase().as_str() {
        "yes" | "y" | "true" | "1" | "on" => Some(true),
        "no" | "n" | "false" | "0" | "off" | "" => Some(false),
        _ => None,
    }
}

/// Whether `text` is a real date written `YYYY-MM-DD`.
pub fn valid_date(text: &str) -> bool {
    let b = text.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return false;
    }
    let num = |r: std::ops::Range<usize>| text.get(r).and_then(|s| s.parse::<u32>().ok());
    let (Some(y), Some(m), Some(d)) = (num(0..4), num(5..7), num(8..10)) else {
        return false;
    };
    if !(1..=12).contains(&m) || d == 0 {
        return false;
    }
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let days = match m {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    d <= days
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_numbers_read_well() {
        assert_eq!(plain(1.25), "1.25");
        assert_eq!(plain(1500.0), "1500");
        assert_eq!(plain(0.000_125), "0.000125");
        assert_eq!(plain(-0.0), "0");
        assert_eq!(plain(2.0 / 3.0), "0.666667");
    }

    #[test]
    fn dates_are_checked() {
        assert!(valid_date("2024-02-29"));
        assert!(!valid_date("2023-02-29"));
        assert!(!valid_date("2026-13-01"));
        assert!(!valid_date("20-12-2026"));
    }
}
