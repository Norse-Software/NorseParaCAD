//! The drawing as the file keeps it. Read from the document's JSON the way the old program read
//! it (a missing key takes its default, text and numbers are turned into what is wanted) and
//! written back over it; keys this version does not know are kept on every level.

use indexmap::IndexMap;
use serde_json::{Map, Value, json};
use sf_assembly::reading::{extra_of, finish, flag, float, int, text};
use sf_assembly::{ComponentRef, DEFAULT_COLUMNS, DEFAULT_WIDTHS, Row};
use sf_core::params::py_str;
use sf_naming::ShapeRef;

use crate::layout::{SHEET_SIZES, sheet_extent};

// ------------------------------------------------------------------ names

pub const LANDSCAPE: &str = "landscape";
pub const PORTRAIT: &str = "portrait";
pub const FIRST_ANGLE: &str = "first";
pub const THIRD_ANGLE: &str = "third";

pub const BASE: &str = "base";
pub const PROJECTED: &str = "projected";
pub const SECTION: &str = "section";
pub const DETAIL: &str = "detail";
pub const AUXILIARY: &str = "auxiliary";
/// A local section inside a closed outline, drawn over its parent view.
pub const BROKEN_OUT: &str = "broken_out";

pub const VISIBLE_ONLY: &str = "visible";
pub const WITH_HIDDEN: &str = "hidden";

pub const LINEAR: &str = "linear";
pub const ALIGNED: &str = "aligned";
pub const ANGULAR: &str = "angular";
pub const RADIUS: &str = "radius";
pub const DIAMETER: &str = "diameter";
pub const ORDINATE: &str = "ordinate";
pub const BALLOON: &str = "balloon";
pub const NOTE: &str = "note";
pub const LEADER: &str = "leader";
pub const CENTRE_MARK: &str = "centre_mark";
pub const CENTRELINE: &str = "centreline";

pub const DIMENSIONS: [&str; 6] = [LINEAR, ALIGNED, ANGULAR, RADIUS, DIAMETER, ORDINATE];

pub const STATIC: &str = "static";
pub const PROPERTY: &str = "property";
pub const PROMPTED: &str = "prompted";

/// Everything a title block field can ask for.
pub const PROPERTY_KEYS: [&str; 19] = [
    "Model.Name",
    "Model.PartNumber",
    "Model.Material",
    "Model.Mass",
    "Model.Volume",
    "Model.Area",
    "Model.Units",
    "Drawing.Title",
    "Drawing.Author",
    "Drawing.Revision",
    "Drawing.Date",
    "Drawing.Company",
    "Drawing.FileName",
    "Sheet.Name",
    "Sheet.Number",
    "Sheet.Count",
    "Sheet.Size",
    "Sheet.Scale",
    "Sheet.Standard",
];

// ------------------------------------------------------------------ reading helpers

/// `[float(c) for c in list]`, a missing or non-list value giving `default`.
fn floats(v: &Value, key: &str, default: &[f64]) -> Vec<f64> {
    match v.get(key).and_then(Value::as_array) {
        Some(a) => a
            .iter()
            .map(|x| float(&json!({"x": x}), "x", 0.0))
            .collect(),
        None => default.to_vec(),
    }
}

fn float_of(x: &Value) -> f64 {
    float(&json!({"x": x}), "x", 0.0)
}

/// Python truthiness of a JSON value, for `if a`.
pub(crate) fn is_truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|x| x != 0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

/// An ordered map of text or numbers as a JSON object.
fn object<T: Clone + Into<Value>>(m: &IndexMap<String, T>) -> Value {
    Value::Object(
        m.iter()
            .map(|(k, v)| (k.clone(), v.clone().into()))
            .collect(),
    )
}

fn objects(v: &Value, key: &str) -> Vec<Value> {
    v.get(key)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

// ------------------------------------------------------------------ styles

/// How one kind of line or text is drawn. Widths are in millimetres.
#[derive(Debug, Clone, PartialEq)]
pub struct Style {
    pub name: String,
    pub line_width: f64,
    pub text_height: f64,
    pub arrow_size: f64,
    pub colour: String,
    pub extra: Map<String, Value>,
}

impl Default for Style {
    fn default() -> Self {
        Style::new("Default", 0.35, 3.5, 3.0, "#101010")
    }
}

impl Style {
    pub fn new(
        name: &str,
        line_width: f64,
        text_height: f64,
        arrow_size: f64,
        colour: &str,
    ) -> Style {
        Style {
            name: name.to_owned(),
            line_width,
            text_height,
            arrow_size,
            colour: colour.to_owned(),
            extra: Map::new(),
        }
    }

    pub fn from_json(v: &Value) -> Style {
        let b = Style::default();
        Style {
            name: text(v, "name", &b.name),
            line_width: float(v, "line_width", b.line_width),
            text_height: float(v, "text_height", b.text_height),
            arrow_size: float(v, "arrow_size", b.arrow_size),
            colour: text(v, "colour", &b.colour),
            extra: extra_of(
                v,
                &["name", "line_width", "text_height", "arrow_size", "colour"],
            ),
        }
    }

    pub fn to_json(&self) -> Value {
        let mut m = Map::new();
        m.insert("name".into(), json!(self.name));
        m.insert("line_width".into(), json!(self.line_width));
        m.insert("text_height".into(), json!(self.text_height));
        m.insert("arrow_size".into(), json!(self.arrow_size));
        m.insert("colour".into(), json!(self.colour));
        finish(m, &self.extra)
    }
}

/// The pen widths an ISO drawing is made of.
pub fn default_styles() -> IndexMap<String, Style> {
    let s = |name, w, h, a| Style::new(name, w, h, a, "#101010");
    let mut m = IndexMap::new();
    m.insert("visible".into(), s("Visible", 0.5, 3.5, 3.0));
    m.insert(
        "hidden".into(),
        Style::new("Hidden", 0.25, 3.5, 3.0, "#404040"),
    );
    m.insert("outline".into(), s("Outline", 0.35, 3.5, 3.0));
    m.insert(
        "smooth".into(),
        Style::new("Tangent", 0.18, 3.5, 3.0, "#606060"),
    );
    m.insert(
        "centre".into(),
        Style::new("Centre", 0.18, 3.5, 3.0, "#8a2020"),
    );
    m.insert("dimension".into(), s("Dimension", 0.25, 3.5, 3.0));
    m.insert("text".into(), s("Text", 0.25, 3.5, 3.0));
    m.insert("border".into(), s("Border", 0.7, 3.5, 3.0));
    m.insert("section".into(), s("Section", 0.5, 5.0, 4.0));
    m.insert("hatch".into(), s("Hatch", 0.18, 3.5, 3.0));
    m
}

// ------------------------------------------------------------------ title block and border

/// One piece of text in a title block: typed in, resolved from a property each time it is
/// drawn, or asked for once when the block is placed.
#[derive(Debug, Clone, PartialEq)]
pub struct TextField {
    pub name: String,
    pub kind: String,
    /// Static text, or the property key.
    pub text: String,
    /// What a prompted field was answered with.
    pub value: String,
    pub x: f64,
    pub y: f64,
    pub height: f64,
    pub bold: bool,
    pub align: String,
    pub extra: Map<String, Value>,
}

impl TextField {
    pub fn new(
        name: &str,
        kind: &str,
        text: &str,
        x: f64,
        y: f64,
        height: f64,
        bold: bool,
    ) -> TextField {
        TextField {
            name: name.to_owned(),
            kind: kind.to_owned(),
            text: text.to_owned(),
            value: String::new(),
            x,
            y,
            height,
            bold,
            align: "left".to_owned(),
            extra: Map::new(),
        }
    }

    pub fn from_json(v: &Value) -> TextField {
        TextField {
            name: text(v, "name", ""),
            kind: text(v, "kind", STATIC),
            text: text(v, "text", ""),
            value: text(v, "value", ""),
            x: float(v, "x", 0.0),
            y: float(v, "y", 0.0),
            height: float(v, "height", 3.5),
            bold: flag(v, "bold", false),
            align: text(v, "align", "left"),
            extra: extra_of(
                v,
                &[
                    "name", "kind", "text", "value", "x", "y", "height", "bold", "align",
                ],
            ),
        }
    }

    pub fn to_json(&self) -> Value {
        let mut m = Map::new();
        m.insert("name".into(), json!(self.name));
        m.insert("kind".into(), json!(self.kind));
        m.insert("text".into(), json!(self.text));
        m.insert("value".into(), json!(self.value));
        m.insert("x".into(), json!(self.x));
        m.insert("y".into(), json!(self.y));
        m.insert("height".into(), json!(self.height));
        m.insert("bold".into(), json!(self.bold));
        m.insert("align".into(), json!(self.align));
        finish(m, &self.extra)
    }
}

/// A reusable block of lines and fields, anchored to a sheet corner.
#[derive(Debug, Clone, PartialEq)]
pub struct TitleBlock {
    pub name: String,
    pub width: f64,
    pub height: f64,
    /// Lines within the block, in its own millimetres from the bottom left.
    pub lines: Vec<Vec<f64>>,
    pub fields: Vec<TextField>,
    pub extra: Map<String, Value>,
}

impl TitleBlock {
    pub fn from_json(v: &Value) -> TitleBlock {
        TitleBlock {
            name: text(v, "name", "Standard"),
            width: float(v, "width", 180.0),
            height: float(v, "height", 46.0),
            lines: v
                .get("lines")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(Value::as_array)
                        .filter(|l| l.len() >= 4)
                        .map(|l| l.iter().map(float_of).collect())
                        .collect()
                })
                .unwrap_or_default(),
            fields: objects(v, "fields")
                .iter()
                .map(TextField::from_json)
                .collect(),
            extra: extra_of(v, &["name", "width", "height", "lines", "fields"]),
        }
    }

    pub fn to_json(&self) -> Value {
        let mut m = Map::new();
        m.insert("name".into(), json!(self.name));
        m.insert("width".into(), json!(self.width));
        m.insert("height".into(), json!(self.height));
        m.insert("lines".into(), json!(self.lines));
        m.insert(
            "fields".into(),
            Value::Array(self.fields.iter().map(TextField::to_json).collect()),
        );
        finish(m, &self.extra)
    }
}

/// The block the shipped templates use: ISO-ish, and readable.
pub fn standard_title_block() -> TitleBlock {
    let (w, h) = (180.0, 46.0);
    let f = |n: &str, k: &str, t: &str, x: f64, y: f64, ht: f64, bold: bool| {
        TextField::new(n, k, t, x, y, ht, bold)
    };
    let small = 2.5;
    TitleBlock {
        name: "Standard".into(),
        width: w,
        height: h,
        lines: vec![
            vec![0.0, 0.0, w, 0.0],
            vec![0.0, h, w, h],
            vec![0.0, 0.0, 0.0, h],
            vec![w, 0.0, w, h],
            vec![0.0, 30.0, w, 30.0],
            vec![0.0, 15.0, w, 15.0],
            vec![110.0, 30.0, 110.0, h],
            vec![45.0, 0.0, 45.0, 30.0],
            vec![90.0, 0.0, 90.0, 30.0],
            vec![135.0, 0.0, 135.0, 30.0],
        ],
        fields: vec![
            f("title", PROPERTY, "Drawing.Title", 4.0, 36.0, 6.0, true),
            f(
                "company",
                PROPERTY,
                "Drawing.Company",
                114.0,
                38.0,
                3.5,
                true,
            ),
            f("drawn_label", STATIC, "DRAWN", 114.0, 32.5, small, false),
            f(
                "author",
                PROPERTY,
                "Drawing.Author",
                134.0,
                32.5,
                small,
                false,
            ),
            f(
                "material_label",
                STATIC,
                "MATERIAL",
                2.0,
                25.0,
                small,
                false,
            ),
            f(
                "material",
                PROPERTY,
                "Model.Material",
                2.0,
                18.0,
                3.5,
                false,
            ),
            f("mass_label", STATIC, "MASS", 47.0, 25.0, small, false),
            f("mass", PROPERTY, "Model.Mass", 47.0, 18.0, 3.5, false),
            f("scale_label", STATIC, "SCALE", 92.0, 25.0, small, false),
            f("scale", PROPERTY, "Sheet.Scale", 92.0, 18.0, 3.5, false),
            f("sheet_label", STATIC, "SHEET", 137.0, 25.0, small, false),
            f("sheet", PROPERTY, "Sheet.Number", 137.0, 18.0, 3.5, false),
            f("part_label", STATIC, "PART NUMBER", 2.0, 10.0, small, false),
            f("part", PROPERTY, "Model.PartNumber", 2.0, 3.0, 5.0, true),
            f("rev_label", STATIC, "REV", 137.0, 10.0, small, false),
            f(
                "revision",
                PROPERTY,
                "Drawing.Revision",
                137.0,
                3.0,
                5.0,
                true,
            ),
            f("size_label", STATIC, "SIZE", 92.0, 10.0, small, false),
            f("size", PROPERTY, "Sheet.Size", 92.0, 3.0, 3.5, false),
            f("date_label", STATIC, "DATE", 47.0, 10.0, small, false),
            f("date", PROPERTY, "Drawing.Date", 47.0, 3.0, 3.5, false),
        ],
        extra: Map::new(),
    }
}

/// The frame round a sheet, with zone letters and numbers up the edges.
#[derive(Debug, Clone, PartialEq)]
pub struct Border {
    pub name: String,
    pub margin: f64,
    /// Room for a filing punch.
    pub left_margin: f64,
    pub zones: bool,
    pub zone_size: f64,
    pub extra: Map<String, Value>,
}

impl Default for Border {
    fn default() -> Self {
        Border {
            name: "Standard".into(),
            margin: 10.0,
            left_margin: 20.0,
            zones: true,
            zone_size: 6.0,
            extra: Map::new(),
        }
    }
}

impl Border {
    pub fn from_json(v: &Value) -> Border {
        let b = Border::default();
        Border {
            name: text(v, "name", &b.name),
            margin: float(v, "margin", b.margin),
            left_margin: float(v, "left_margin", b.left_margin),
            zones: flag(v, "zones", b.zones),
            zone_size: float(v, "zone_size", b.zone_size),
            extra: extra_of(v, &["name", "margin", "left_margin", "zones", "zone_size"]),
        }
    }

    pub fn to_json(&self) -> Value {
        let mut m = Map::new();
        m.insert("name".into(), json!(self.name));
        m.insert("margin".into(), json!(self.margin));
        m.insert("left_margin".into(), json!(self.left_margin));
        m.insert("zones".into(), json!(self.zones));
        m.insert("zone_size".into(), json!(self.zone_size));
        finish(m, &self.extra)
    }

    /// The rectangle the drawing lives inside, on a sheet this size: `(x0, y0, x1, y1)`.
    pub fn frame(&self, width: f64, height: f64) -> (f64, f64, f64, f64) {
        (
            self.left_margin,
            self.margin,
            width - self.margin,
            height - self.margin,
        )
    }
}

// ------------------------------------------------------------------ views

/// One view on a sheet. A base view names a model; every other kind takes its geometry from a
/// parent and differs in how it is derived.
#[derive(Debug, Clone, PartialEq)]
pub struct View {
    pub id: i64,
    pub kind: String,
    pub name: String,
    pub parent: i64,
    pub reference: ComponentRef,
    /// Centre, in sheet millimetres.
    pub x: f64,
    pub y: f64,
    /// 0 means "whatever the parent uses".
    pub scale: f64,
    pub orientation: String,
    /// Custom direction and up, if given.
    pub direction: Vec<f64>,
    pub up: Vec<f64>,
    /// "" means inherit.
    pub display: String,
    pub label_visible: bool,
    pub scale_visible: bool,
    // section and detail
    pub letter: String,
    /// `x1, y1, x2, y2` on the parent.
    pub cut: Vec<f64>,
    pub centre: Vec<f64>,
    pub radius: f64,
    /// How far behind the cut line to look.
    pub depth: f64,
    pub hatch: bool,
    /// "" asks the model's material.
    pub hatch_pattern: String,
    pub extra: Map<String, Value>,
}

impl View {
    pub fn new(kind: &str) -> View {
        View::from_json(&json!({"kind": kind}))
    }

    pub fn from_json(v: &Value) -> View {
        View {
            id: int(v, "id", 0),
            kind: text(v, "kind", BASE),
            name: text(v, "name", ""),
            parent: int(v, "parent", 0),
            reference: ComponentRef::from_json(v.get("ref").unwrap_or(&json!({}))),
            x: float(v, "x", 0.0),
            y: float(v, "y", 0.0),
            scale: float(v, "scale", 0.0),
            orientation: text(v, "orientation", "front"),
            direction: floats(v, "direction", &[]),
            up: floats(v, "up", &[]),
            display: text(v, "display", ""),
            label_visible: flag(v, "label_visible", true),
            scale_visible: flag(v, "scale_visible", false),
            letter: text(v, "letter", ""),
            cut: floats(v, "cut", &[]),
            centre: floats(v, "centre", &[]),
            radius: float(v, "radius", 25.0),
            depth: float(v, "depth", 0.0),
            hatch: flag(v, "hatch", true),
            hatch_pattern: text(v, "hatch_pattern", ""),
            extra: extra_of(
                v,
                &[
                    "id",
                    "kind",
                    "name",
                    "parent",
                    "ref",
                    "x",
                    "y",
                    "scale",
                    "orientation",
                    "direction",
                    "up",
                    "display",
                    "label_visible",
                    "scale_visible",
                    "letter",
                    "cut",
                    "centre",
                    "radius",
                    "depth",
                    "hatch",
                    "hatch_pattern",
                ],
            ),
        }
    }

    pub fn to_json(&self) -> Value {
        let mut m = Map::new();
        m.insert("id".into(), json!(self.id));
        m.insert("kind".into(), json!(self.kind));
        m.insert("name".into(), json!(self.name));
        m.insert("parent".into(), json!(self.parent));
        m.insert("ref".into(), self.reference.to_json());
        m.insert("x".into(), json!(self.x));
        m.insert("y".into(), json!(self.y));
        m.insert("scale".into(), json!(self.scale));
        m.insert("orientation".into(), json!(self.orientation));
        m.insert("direction".into(), json!(self.direction));
        m.insert("up".into(), json!(self.up));
        m.insert("display".into(), json!(self.display));
        m.insert("label_visible".into(), json!(self.label_visible));
        m.insert("scale_visible".into(), json!(self.scale_visible));
        m.insert("letter".into(), json!(self.letter));
        m.insert("cut".into(), json!(self.cut));
        m.insert("centre".into(), json!(self.centre));
        m.insert("radius".into(), json!(self.radius));
        m.insert("depth".into(), json!(self.depth));
        m.insert("hatch".into(), json!(self.hatch));
        m.insert("hatch_pattern".into(), json!(self.hatch_pattern));
        finish(m, &self.extra)
    }

    /// What the view is called on the sheet.
    pub fn label(&self) -> String {
        if self.kind == SECTION && !self.letter.is_empty() {
            return format!("SECTION {0}-{0}", self.letter);
        }
        if self.kind == DETAIL && !self.letter.is_empty() {
            return format!("DETAIL {}", self.letter);
        }
        if !self.name.is_empty() {
            return self.name.clone();
        }
        match self.kind.as_str() {
            BASE => "Base View",
            PROJECTED => "Projected View",
            SECTION => "Section View",
            DETAIL => "Detail View",
            AUXILIARY => "Auxiliary View",
            BROKEN_OUT => "Broken-out Section",
            _ => "View",
        }
        .to_owned()
    }
}

// ------------------------------------------------------------------ annotations

/// Something written on a view. Points are in the view's own millimetres, so the note stays put
/// when the view is moved or rescaled. An anchor is a reference to the model vertex a point was
/// snapped to; with it the dimension follows the model.
#[derive(Debug, Clone, PartialEq)]
pub struct Annotation {
    pub id: i64,
    pub kind: String,
    pub view: i64,
    pub points: Vec<Vec<f64>>,
    pub anchors: Vec<Option<ShapeRef>>,
    pub offset: Vec<f64>,
    /// Override; empty means the measured value.
    pub text: String,
    pub prefix: String,
    pub suffix: String,
    /// What it measured when last generated.
    pub value: f64,
    pub sick: bool,
    /// Balloons only: which file this one points at, and the item number the parts list gave it.
    pub component: String,
    pub item: i64,
    /// "" is round; "hex" and "square" also exist.
    pub shape: String,
    /// A linear or ordinate dimension forced to one axis: `horizontal` or `vertical`. Empty
    /// means the axis the two points are further apart on.
    pub axis: String,
    /// The tolerance written after the value, if any.
    pub tolerance: Option<Tolerance>,
    /// A fit written after the value (`H7`), empty for none.
    pub fit: String,
    /// The table this note belongs to (a hole's tag), 0 for none. Taking the table off takes it too.
    pub owner: i64,
    pub extra: Map<String, Value>,
}

impl Annotation {
    pub fn new(kind: &str) -> Annotation {
        Annotation::from_json(&json!({"kind": kind}))
    }

    pub fn from_json(v: &Value) -> Annotation {
        let points = v
            .get("points")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .map(|p| {
                        p.as_array()
                            .map(|p| p.iter().map(float_of).collect())
                            .unwrap_or_default()
                    })
                    .collect()
            })
            .unwrap_or_default();
        let anchors = v
            .get("anchors")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .map(|x| is_truthy(x).then(|| ShapeRef::from_json(x)))
                    .collect()
            })
            .unwrap_or_default();
        Annotation {
            id: int(v, "id", 0),
            kind: text(v, "kind", LINEAR),
            view: int(v, "view", 0),
            points,
            anchors,
            offset: floats(v, "offset", &[0.0, 8.0]),
            text: text(v, "text", ""),
            prefix: text(v, "prefix", ""),
            suffix: text(v, "suffix", ""),
            value: float(v, "value", 0.0),
            sick: flag(v, "sick", false),
            component: text(v, "component", ""),
            item: int(v, "item", 0),
            shape: text(v, "shape", ""),
            axis: text(v, "axis", ""),
            tolerance: v
                .get("tolerance")
                .filter(|t| t.is_object())
                .map(Tolerance::from_json),
            fit: text(v, "fit", ""),
            owner: int(v, "owner", 0),
            extra: extra_of(
                v,
                &[
                    "id",
                    "kind",
                    "view",
                    "points",
                    "anchors",
                    "offset",
                    "text",
                    "prefix",
                    "suffix",
                    "value",
                    "sick",
                    "component",
                    "item",
                    "shape",
                    "axis",
                    "tolerance",
                    "fit",
                    "owner",
                ],
            ),
        }
    }

    pub fn to_json(&self) -> Value {
        let mut m = Map::new();
        m.insert("id".into(), json!(self.id));
        m.insert("kind".into(), json!(self.kind));
        m.insert("view".into(), json!(self.view));
        m.insert("points".into(), json!(self.points));
        m.insert(
            "anchors".into(),
            Value::Array(
                self.anchors
                    .iter()
                    .map(|a| a.as_ref().map_or(Value::Null, ShapeRef::to_json))
                    .collect(),
            ),
        );
        m.insert("offset".into(), json!(self.offset));
        m.insert("text".into(), json!(self.text));
        m.insert("prefix".into(), json!(self.prefix));
        m.insert("suffix".into(), json!(self.suffix));
        m.insert("value".into(), json!(self.value));
        m.insert("sick".into(), json!(self.sick));
        m.insert("component".into(), json!(self.component));
        m.insert("item".into(), json!(self.item));
        m.insert("shape".into(), json!(self.shape));
        // the newer members are written only when they say something, so a drawing that uses
        // none of them is the file it always was
        if !self.axis.is_empty() {
            m.insert("axis".into(), json!(self.axis));
        }
        if let Some(t) = &self.tolerance {
            m.insert("tolerance".into(), t.to_json());
        }
        if !self.fit.is_empty() {
            m.insert("fit".into(), json!(self.fit));
        }
        if self.owner != 0 {
            m.insert("owner".into(), json!(self.owner));
        }
        finish(m, &self.extra)
    }

    /// Whether a DXF carries this note's lines and arrows and not only its words. The older kinds
    /// of note went out as their words alone, and still do, so a drawing made before the newer
    /// ones came is written as it always was; what the newer ones add goes out whole.
    pub fn whole_in_dxf(&self) -> bool {
        !self.axis.is_empty()
            || self.tolerance.is_some()
            || !self.fit.is_empty()
            || self.owner != 0
            || matches!(self.shape.as_str(), "mark" | "line" | "callout")
            || crate::symbols::is_symbol(&self.kind)
            || crate::richnote::handles(self)
    }

    /// Whether this is tied to the model or just sitting on the paper.
    pub fn anchored(&self) -> bool {
        self.anchors.iter().any(Option::is_some)
    }

    /// What this dimension reads, from the points it holds.
    pub fn measure(&self) -> f64 {
        let p = &self.points;
        let spread = |a: &[f64], b: &[f64]| {
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            (dx, dy)
        };
        let enough = |n: usize| p.len() >= n && p.iter().take(n).all(|q| q.len() >= 2);
        match self.kind.as_str() {
            LINEAR | ALIGNED | ORDINATE if enough(2) => {
                let (dx, dy) = spread(&p[0], &p[1]);
                if self.kind == ALIGNED {
                    dx.hypot(dy)
                } else if self.axis == "horizontal" || self.axis == "vertical" {
                    // forced to an axis: an ordinate keeps its sign (a coordinate from the
                    // datum), a distance does not
                    let d = if self.axis == "horizontal" { dx } else { dy };
                    if self.kind == ORDINATE { d } else { d.abs() }
                } else if dx.abs() >= dy.abs() {
                    // linear (and ordinate, from its datum) measures along whichever axis the
                    // pair is spread on
                    dx.abs()
                } else {
                    dy.abs()
                }
            }
            RADIUS | DIAMETER if enough(2) => {
                let (dx, dy) = spread(&p[0], &p[1]);
                dx.hypot(dy) * if self.kind == DIAMETER { 2.0 } else { 1.0 }
            }
            ANGULAR if enough(3) => {
                let (ax, ay) = (p[0][0] - p[1][0], p[0][1] - p[1][1]);
                let (bx, by) = (p[2][0] - p[1][0], p[2][1] - p[1][1]);
                (ax * by - ay * bx)
                    .atan2(ax * bx + ay * by)
                    .to_degrees()
                    .abs()
            }
            _ => 0.0,
        }
    }

    /// The text drawn, measured back to model size, in one piece: the value, the fit and the
    /// tolerance after it (`25 H7 +0.2/-0.1`).
    pub fn caption(&self, scale: f64) -> String {
        self.caption_parts(scale).flat()
    }

    /// The text drawn as the pieces a painter puts down: the line of text, and when the
    /// tolerance is two numbers one over the other, those. Text typed in is said as it is,
    /// with no fit and no tolerance after it.
    pub fn caption_parts(&self, scale: f64) -> Caption {
        if !self.text.is_empty() {
            return Caption::plain(self.text.clone());
        }
        if self.kind == BALLOON {
            return Caption::plain(if self.item != 0 {
                self.item.to_string()
            } else {
                "?".into()
            });
        }
        let scale = if scale == 0.0 { 1.0 } else { scale };
        if self.kind == ANGULAR {
            return Caption::plain(format!(
                "{}{:.1}°{}",
                self.prefix,
                self.measure(),
                self.suffix
            ));
        }
        let symbol = match self.kind.as_str() {
            RADIUS => "R",
            DIAMETER => "⌀",
            _ => "",
        };
        let value = self.measure() / scale;
        let fit = if self.fit.is_empty() {
            String::new()
        } else {
            format!(" {}", self.fit)
        };
        let Some(tol) = &self.tolerance else {
            return Caption::plain(format!(
                "{}{}{}{}{}",
                self.prefix,
                symbol,
                trim(value),
                self.suffix,
                fit
            ));
        };
        match tol.kind.as_str() {
            TOL_SYMMETRIC => Caption::plain(format!(
                "{}{}{}{}{} ±{}",
                self.prefix,
                symbol,
                trim(value),
                self.suffix,
                fit,
                tol_number(tol.plus)
            )),
            TOL_FIT | TOL_FIT_LIMITS => {
                // the deviations come from the fit class and the size (ISO 286): a size that is
                // out of the table, or a class it does not have, leaves the plain value and fit
                let Ok(classes) = sf_standards::iso286::fit_deviations(value, &self.fit) else {
                    return Caption::plain(format!(
                        "{}{}{}{}{}",
                        self.prefix,
                        symbol,
                        trim(value),
                        self.suffix,
                        fit
                    ));
                };
                if let [hole, shaft] = classes.as_slice() {
                    // a fit of two classes: the hole's limits over the shaft's, each with its class
                    return if tol.kind == TOL_FIT {
                        Caption {
                            main: format!(
                                "{}{}{}{}{}",
                                self.prefix,
                                symbol,
                                trim(value),
                                self.suffix,
                                fit
                            ),
                            stacked: [hole, shaft]
                                .map(|(c, u, l)| {
                                    format!("{c} {}/{}", tol_signed(*u), tol_signed(*l))
                                })
                                .to_vec(),
                            full_size: false,
                        }
                    } else {
                        Caption {
                            main: format!("{}{}{}", self.prefix, symbol, fit.trim_start()),
                            stacked: [hole, shaft]
                                .map(|(c, u, l)| {
                                    format!(
                                        "{c} {}/{}{}",
                                        tol_number(value + u),
                                        tol_number(value + l),
                                        self.suffix
                                    )
                                })
                                .to_vec(),
                            full_size: true,
                        }
                    };
                }
                let (_, upper, lower) = classes[0].clone();
                if tol.kind == TOL_FIT {
                    Caption {
                        main: format!(
                            "{}{}{}{}{}",
                            self.prefix,
                            symbol,
                            trim(value),
                            self.suffix,
                            fit
                        ),
                        stacked: vec![tol_signed(upper), tol_signed(lower)],
                        full_size: false,
                    }
                } else {
                    Caption {
                        main: format!("{}{}{}", self.prefix, symbol, fit.trim_start()),
                        stacked: vec![
                            format!("{}{}", tol_number(value + upper), self.suffix),
                            format!("{}{}", tol_number(value + lower), self.suffix),
                        ],
                        full_size: true,
                    }
                }
            }
            TOL_LIMITS => Caption {
                main: format!("{}{}{}", self.prefix, symbol, fit.trim_start()),
                stacked: vec![
                    format!("{}{}", tol_number(tol.upper_limit(value)), self.suffix),
                    format!("{}{}", tol_number(tol.lower_limit(value)), self.suffix),
                ],
                full_size: true,
            },
            _ => Caption {
                main: format!(
                    "{}{}{}{}{}",
                    self.prefix,
                    symbol,
                    trim(value),
                    self.suffix,
                    fit
                ),
                stacked: vec![tol_signed(tol.plus), tol_signed(-tol.minus)],
                full_size: false,
            },
        }
    }
}

/// A dimension's text in the pieces it is drawn in.
#[derive(Debug, Clone, PartialEq)]
pub struct Caption {
    /// The text on the dimension line.
    pub main: String,
    /// Two small lines to its right, the upper limit over the lower: empty when there are none.
    pub stacked: Vec<String>,
    /// The stacked lines are as big as the main text (limits) and not smaller (deviations).
    pub full_size: bool,
}

impl Caption {
    fn plain(main: String) -> Caption {
        Caption {
            main,
            stacked: vec![],
            full_size: false,
        }
    }

    /// All of it on one line, the two stacked numbers split by a slash.
    pub fn flat(&self) -> String {
        if self.stacked.is_empty() {
            return self.main.clone();
        }
        // (the lines of a fit of two classes each start with their class: they are split apart)
        let named = self.stacked.iter().any(|s| s.contains(' '));
        let stack = self.stacked.join(if named { "; " } else { "/" });
        if self.main.is_empty() {
            stack
        } else {
            format!("{} {stack}", self.main)
        }
    }
}

pub const TOL_SYMMETRIC: &str = "symmetric";
pub const TOL_LIMITS: &str = "limits";
pub const TOL_DEVIATION: &str = "deviation";
/// The deviations are worked out from the dimension's `fit` class and size (ISO 286): written as
/// `25 H7` with `+0.021` over `0` after it.
pub const TOL_FIT: &str = "fit";
/// Like `fit`, but the two limits themselves are written in place of the value (`25.021` over `25`).
pub const TOL_FIT_LIMITS: &str = "fit_limits";

/// How far a dimension may be off, in model millimetres.
///
/// `symmetric` is `value ±plus`. `deviation` is `value +plus/-minus`: `plus` is how far above the
/// value the upper limit is and `minus` how far below it the lower limit is (a positive number;
/// a negative one puts the lower limit above the value). `limits` writes the two limits
/// themselves (`value + plus` over `value - minus`) in place of the value.
#[derive(Debug, Clone, PartialEq)]
pub struct Tolerance {
    pub kind: String,
    pub plus: f64,
    pub minus: f64,
}

impl Tolerance {
    pub fn from_json(v: &Value) -> Tolerance {
        Tolerance {
            kind: text(v, "kind", TOL_SYMMETRIC),
            plus: float(v, "plus", 0.0),
            minus: float(v, "minus", 0.0),
        }
    }

    pub fn to_json(&self) -> Value {
        json!({"kind": self.kind, "plus": self.plus, "minus": self.minus})
    }

    /// The largest the dimension may be, for a nominal value.
    pub fn upper_limit(&self, nominal: f64) -> f64 {
        nominal + self.plus
    }

    /// The smallest the dimension may be, for a nominal value.
    pub fn lower_limit(&self, nominal: f64) -> f64 {
        nominal
            - if self.kind == TOL_SYMMETRIC {
                self.plus
            } else {
                self.minus
            }
    }
}

/// A tolerance's number: up to four decimals (a half micrometre is a real value in ISO 286), no trailing zeros.
fn tol_number(value: f64) -> String {
    let t = format!("{:.4}", value.abs());
    let t = if t.contains('.') {
        t.trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        t
    };
    if value < 0.0 && t != "0" {
        format!("-{t}")
    } else {
        t
    }
}

/// A deviation with its sign: `+0.2`, `-0.1`, and a plain `0` for none.
fn tol_signed(value: f64) -> String {
    let t = tol_number(value);
    if t == "0" || t.starts_with('-') {
        t
    } else {
        format!("+{t}")
    }
}

/// `"%.2f"` with the trailing zeros and point taken off.
pub(crate) fn trim(value: f64) -> String {
    let t = format!("{value:.2}");
    if t.contains('.') {
        t.trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        t
    }
}

// ------------------------------------------------------------------ parts list and sheets

/// A table of what the sheet's assembly is made of. It holds where the table goes and which
/// columns it shows; the rows are read from the assembly each time the drawing is rebuilt, and
/// the last ones are kept so a drawing opened away from its models can still show them.
#[derive(Debug, Clone, PartialEq)]
pub struct PartsList {
    pub id: i64,
    /// Which view's model it lists; 0 is the base.
    pub view: i64,
    /// The corner it grows from, in sheet millimetres.
    pub x: f64,
    pub y: f64,
    pub corner: String,
    pub columns: Vec<String>,
    pub widths: IndexMap<String, f64>,
    pub row_height: f64,
    pub text_height: f64,
    pub heading: bool,
    pub recurse: bool,
    pub rows: Vec<Row>,
    pub extra: Map<String, Value>,
}

impl PartsList {
    pub fn new() -> PartsList {
        PartsList::from_json(&json!({}))
    }

    pub fn from_json(v: &Value) -> PartsList {
        let default: Vec<String> = DEFAULT_COLUMNS.iter().map(|c| (*c).to_owned()).collect();
        let columns: Vec<String> = v
            .get("columns")
            .and_then(Value::as_array)
            .map(|a| a.iter().map(py_str).collect())
            .unwrap_or_else(|| default.clone());
        let widths = v
            .get("widths")
            .and_then(Value::as_object)
            .map(|o| o.iter().map(|(k, x)| (k.clone(), float_of(x))).collect())
            .unwrap_or_default();
        PartsList {
            id: int(v, "id", 0),
            view: int(v, "view", 0),
            x: float(v, "x", 0.0),
            y: float(v, "y", 0.0),
            corner: text(v, "corner", "bottom-right"),
            columns: if columns.is_empty() { default } else { columns },
            widths,
            row_height: float(v, "row_height", 8.0),
            text_height: float(v, "text_height", 3.0),
            heading: flag(v, "heading", true),
            recurse: flag(v, "recurse", false),
            rows: objects(v, "rows").iter().map(Row::from_json).collect(),
            extra: extra_of(
                v,
                &[
                    "id",
                    "view",
                    "x",
                    "y",
                    "corner",
                    "columns",
                    "widths",
                    "row_height",
                    "text_height",
                    "heading",
                    "recurse",
                    "rows",
                ],
            ),
        }
    }

    pub fn to_json(&self) -> Value {
        let mut m = Map::new();
        m.insert("id".into(), json!(self.id));
        m.insert("view".into(), json!(self.view));
        m.insert("x".into(), json!(self.x));
        m.insert("y".into(), json!(self.y));
        m.insert("corner".into(), json!(self.corner));
        m.insert("columns".into(), json!(self.columns));
        m.insert("widths".into(), object(&self.widths));
        m.insert("row_height".into(), json!(self.row_height));
        m.insert("text_height".into(), json!(self.text_height));
        m.insert("heading".into(), json!(self.heading));
        m.insert("recurse".into(), json!(self.recurse));
        m.insert(
            "rows".into(),
            Value::Array(self.rows.iter().map(Row::to_json).collect()),
        );
        finish(m, &self.extra)
    }

    pub fn column_width(&self, column: &str) -> f64 {
        self.widths.get(column).copied().unwrap_or_else(|| {
            DEFAULT_WIDTHS
                .iter()
                .find(|(c, _)| *c == column)
                .map_or(30.0, |(_, w)| *w)
        })
    }

    pub fn width(&self) -> f64 {
        self.columns.iter().map(|c| self.column_width(c)).sum()
    }

    pub fn height(&self) -> f64 {
        let lines = self.rows.len() + usize::from(self.heading);
        lines.max(1) as f64 * self.row_height
    }

    /// The bottom-left of the table, whichever corner was placed.
    pub fn origin(&self) -> (f64, f64) {
        let (w, h) = (self.width(), self.height());
        let x = if self.corner.contains("right") {
            self.x - w
        } else {
            self.x
        };
        let y = if self.corner.contains("bottom") {
            self.y
        } else {
            self.y - h
        };
        (x, y)
    }

    pub fn bounds(&self) -> (f64, f64, f64, f64) {
        let (x, y) = self.origin();
        (x, y, x + self.width(), y + self.height())
    }
}

impl Default for PartsList {
    fn default() -> Self {
        PartsList::new()
    }
}

// ------------------------------------------------------------------ tables

pub const HOLE_TABLE: &str = "hole";
pub const REVISION_TABLE: &str = "revision";
pub const CUSTOM_TABLE: &str = "custom";

/// A table of words written on a sheet: holes with their places, revisions, or anything typed
/// in. It holds its cells as text, where it goes and how wide each column is.
#[derive(Debug, Clone, PartialEq)]
pub struct Table {
    pub id: i64,
    /// `hole`, `revision` or `custom`.
    pub kind: String,
    /// A row across the top, empty for none.
    pub title: String,
    /// The view a hole table was made from; 0 for the others.
    pub view: i64,
    /// The corner it is placed by, in sheet millimetres.
    pub x: f64,
    pub y: f64,
    pub corner: String,
    pub columns: Vec<String>,
    /// One width for each column, in millimetres.
    pub widths: Vec<f64>,
    pub rows: Vec<Vec<String>>,
    pub row_height: f64,
    pub text_height: f64,
    /// The column names as a row of their own.
    pub heading: bool,
    /// A hole table's origin on its view, in the view's millimetres.
    pub origin: Vec<f64>,
    pub extra: Map<String, Value>,
}

impl Table {
    pub fn new(kind: &str) -> Table {
        Table::from_json(&json!({"kind": kind}))
    }

    pub fn from_json(v: &Value) -> Table {
        let strings = |x: &Value| -> Vec<String> {
            x.as_array()
                .map(|a| a.iter().map(py_str).collect())
                .unwrap_or_default()
        };
        Table {
            id: int(v, "id", 0),
            kind: text(v, "kind", CUSTOM_TABLE),
            title: text(v, "title", ""),
            view: int(v, "view", 0),
            x: float(v, "x", 0.0),
            y: float(v, "y", 0.0),
            corner: text(v, "corner", "bottom-left"),
            columns: v.get("columns").map(strings).unwrap_or_default(),
            widths: floats(v, "widths", &[]),
            rows: v
                .get("rows")
                .and_then(Value::as_array)
                .map(|a| a.iter().map(strings).collect())
                .unwrap_or_default(),
            row_height: float(v, "row_height", 7.0),
            text_height: float(v, "text_height", 3.0),
            heading: flag(v, "heading", true),
            origin: floats(v, "origin", &[]),
            extra: extra_of(
                v,
                &[
                    "id",
                    "kind",
                    "title",
                    "view",
                    "x",
                    "y",
                    "corner",
                    "columns",
                    "widths",
                    "rows",
                    "row_height",
                    "text_height",
                    "heading",
                    "origin",
                ],
            ),
        }
    }

    pub fn to_json(&self) -> Value {
        let mut m = Map::new();
        m.insert("id".into(), json!(self.id));
        m.insert("kind".into(), json!(self.kind));
        m.insert("title".into(), json!(self.title));
        m.insert("view".into(), json!(self.view));
        m.insert("x".into(), json!(self.x));
        m.insert("y".into(), json!(self.y));
        m.insert("corner".into(), json!(self.corner));
        m.insert("columns".into(), json!(self.columns));
        m.insert("widths".into(), json!(self.widths));
        m.insert("rows".into(), json!(self.rows));
        m.insert("row_height".into(), json!(self.row_height));
        m.insert("text_height".into(), json!(self.text_height));
        m.insert("heading".into(), json!(self.heading));
        m.insert("origin".into(), json!(self.origin));
        finish(m, &self.extra)
    }

    pub fn column_width(&self, column: usize) -> f64 {
        self.widths.get(column).copied().unwrap_or(30.0)
    }

    pub fn width(&self) -> f64 {
        (0..self.columns.len()).map(|c| self.column_width(c)).sum()
    }

    /// The rows it is tall: the title, the heading and the cells.
    pub fn lines(&self) -> usize {
        self.rows.len() + usize::from(self.heading) + usize::from(!self.title.is_empty())
    }

    pub fn height(&self) -> f64 {
        self.lines().max(1) as f64 * self.row_height
    }

    /// The bottom-left of the table, whichever corner it was placed by.
    pub fn origin_point(&self) -> (f64, f64) {
        let (w, h) = (self.width(), self.height());
        let x = if self.corner.contains("right") {
            self.x - w
        } else {
            self.x
        };
        let y = if self.corner.contains("bottom") {
            self.y
        } else {
            self.y - h
        };
        (x, y)
    }

    pub fn bounds(&self) -> (f64, f64, f64, f64) {
        let (x, y) = self.origin_point();
        (x, y, x + self.width(), y + self.height())
    }
}

/// How wide each column has to be to hold its heading and its cells.
pub fn fitted_widths(columns: &[String], rows: &[Vec<String>], text_height: f64) -> Vec<f64> {
    columns
        .iter()
        .enumerate()
        .map(|(i, name)| {
            let mut w = crate::text::text_width(name, text_height, true);
            for row in rows {
                if let Some(cell) = row.get(i) {
                    w = w.max(crate::text::text_width(cell, text_height, false));
                }
            }
            (w + 4.0).max(10.0).ceil()
        })
        .collect()
}

/// One page, with everything on it.
#[derive(Debug, Clone, PartialEq)]
pub struct Sheet {
    pub id: i64,
    pub name: String,
    pub size: String,
    pub orientation: String,
    pub custom: Vec<f64>,
    /// Names a border resource, "" for none.
    pub border: String,
    /// Names a title block resource.
    pub title_block: String,
    pub field_values: IndexMap<String, String>,
    pub views: Vec<View>,
    pub annotations: Vec<Annotation>,
    pub parts_lists: Vec<PartsList>,
    /// Hole, revision and other tables of words.
    pub tables: Vec<Table>,
    pub extra: Map<String, Value>,
}

impl Sheet {
    pub fn from_json(v: &Value) -> Sheet {
        let values = v
            .get("field_values")
            .and_then(Value::as_object)
            .map(|o| o.iter().map(|(k, x)| (k.clone(), py_str(x))).collect())
            .unwrap_or_default();
        Sheet {
            id: int(v, "id", 0),
            name: text(v, "name", "Sheet1"),
            size: text(v, "size", "A3"),
            orientation: text(v, "orientation", LANDSCAPE),
            custom: floats(v, "custom", &[420.0, 297.0]),
            border: text(v, "border", "Standard"),
            title_block: text(v, "title_block", "Standard"),
            field_values: values,
            views: objects(v, "views").iter().map(View::from_json).collect(),
            annotations: objects(v, "annotations")
                .iter()
                .map(Annotation::from_json)
                .collect(),
            parts_lists: objects(v, "parts_lists")
                .iter()
                .map(PartsList::from_json)
                .collect(),
            tables: objects(v, "tables").iter().map(Table::from_json).collect(),
            extra: extra_of(
                v,
                &[
                    "id",
                    "name",
                    "size",
                    "orientation",
                    "custom",
                    "border",
                    "title_block",
                    "field_values",
                    "views",
                    "annotations",
                    "parts_lists",
                    "tables",
                ],
            ),
        }
    }

    pub fn to_json(&self) -> Value {
        let mut m = Map::new();
        m.insert("id".into(), json!(self.id));
        m.insert("name".into(), json!(self.name));
        m.insert("size".into(), json!(self.size));
        m.insert("orientation".into(), json!(self.orientation));
        m.insert("custom".into(), json!(self.custom));
        m.insert("border".into(), json!(self.border));
        m.insert("title_block".into(), json!(self.title_block));
        m.insert("field_values".into(), object(&self.field_values));
        m.insert(
            "views".into(),
            Value::Array(self.views.iter().map(View::to_json).collect()),
        );
        m.insert(
            "annotations".into(),
            Value::Array(self.annotations.iter().map(Annotation::to_json).collect()),
        );
        m.insert(
            "parts_lists".into(),
            Value::Array(self.parts_lists.iter().map(PartsList::to_json).collect()),
        );
        if !self.tables.is_empty() {
            m.insert(
                "tables".into(),
                Value::Array(self.tables.iter().map(Table::to_json).collect()),
            );
        }
        finish(m, &self.extra)
    }

    /// The paper, in millimetres.
    pub fn extent(&self) -> (f64, f64) {
        sheet_extent(&self.size, &self.orientation, Some(&self.custom))
    }

    pub fn view(&self, id: i64) -> Option<&View> {
        self.views.iter().find(|v| v.id == id)
    }

    pub fn children_of(&self, id: i64) -> Vec<&View> {
        self.views.iter().filter(|v| v.parent == id).collect()
    }

    /// The view the `{Model.*}` fields speak for: the first base on it.
    pub fn base_view(&self) -> Option<&View> {
        self.views.iter().find(|v| v.kind == BASE)
    }

    pub fn annotations_for(&self, id: i64) -> Vec<&Annotation> {
        self.annotations.iter().filter(|a| a.view == id).collect()
    }

    pub fn parts_list(&self, id: i64) -> Option<&PartsList> {
        self.parts_lists.iter().find(|p| p.id == id)
    }

    pub fn table(&self, id: i64) -> Option<&Table> {
        self.tables.iter().find(|t| t.id == id)
    }
}

// ------------------------------------------------------------------ the document

/// A drawing: sheets of views generated from models it does not own.
#[derive(Debug, Clone, PartialEq)]
pub struct Drawing {
    pub standard: String,
    pub properties: IndexMap<String, String>,
    pub styles: IndexMap<String, Style>,
    pub borders: IndexMap<String, Border>,
    pub title_blocks: IndexMap<String, TitleBlock>,
    pub sheets: Vec<Sheet>,
    pub active_sheet: i64,
    /// What each referenced file looked like when its views were generated.
    pub hashes: IndexMap<String, String>,
    next_id: i64,
    resources_extra: Map<String, Value>,
}

impl Default for Drawing {
    fn default() -> Self {
        Drawing::new()
    }
}

impl Drawing {
    /// A new drawing with nothing on it: no sheet yet.
    pub fn new() -> Drawing {
        let mut properties = IndexMap::new();
        for (k, v) in [
            ("Title", ""),
            ("Author", ""),
            ("Company", ""),
            ("Revision", "A"),
            ("Date", ""),
        ] {
            properties.insert(k.to_owned(), v.to_owned());
        }
        Drawing {
            standard: "ISO".into(),
            properties,
            styles: default_styles(),
            borders: IndexMap::from([("Standard".to_owned(), Border::default())]),
            title_blocks: IndexMap::from([("Standard".to_owned(), standard_title_block())]),
            sheets: Vec::new(),
            active_sheet: 0,
            hashes: IndexMap::new(),
            next_id: 1,
            resources_extra: Map::new(),
        }
    }

    pub fn new_id(&mut self) -> i64 {
        let i = self.next_id;
        self.next_id += 1;
        i
    }

    /// `first` or `third`, from the standard.
    pub fn angle(&self) -> &'static str {
        match self.standard.as_str() {
            "ANSI" => THIRD_ANGLE,
            _ => FIRST_ANGLE,
        }
    }

    pub fn sheet(&self, id: i64) -> Option<&Sheet> {
        self.sheets.iter().find(|s| s.id == id)
    }

    pub fn active(&self) -> Option<&Sheet> {
        self.sheet(self.active_sheet)
            .or_else(|| self.sheets.first())
    }

    pub fn unique_sheet_name(&self, base: &str) -> String {
        let mut i = 1;
        while self.sheets.iter().any(|s| s.name == format!("{base}{i}")) {
            i += 1;
        }
        format!("{base}{i}")
    }

    /// Add a sheet of a standard size.
    pub fn add_sheet(&mut self, size: &str, orientation: &str, name: &str) -> i64 {
        let id = self.new_id();
        let name = if name.is_empty() {
            self.unique_sheet_name("Sheet")
        } else {
            name.to_owned()
        };
        let (w, h) = SHEET_SIZES
            .iter()
            .find(|(n, _, _)| *n == size)
            .map_or((420.0, 297.0), |(_, w, h)| (*w, *h));
        let mut sheet = Sheet::from_json(&json!({"id": id, "name": name, "size": size,
                                                  "orientation": orientation}));
        sheet.custom = vec![w, h];
        self.sheets.push(sheet);
        if self.active_sheet == 0 {
            self.active_sheet = id;
        }
        id
    }

    /// A view's scale, following the chain up to whoever sets one.
    pub fn view_scale(&self, sheet: &Sheet, view: &View) -> f64 {
        let mut seen: Vec<i64> = Vec::new();
        let mut current = Some(view);
        while let Some(v) = current {
            if seen.contains(&v.id) {
                break;
            }
            if v.scale > 0.0 {
                return v.scale;
            }
            seen.push(v.id);
            current = sheet.view(v.parent);
        }
        1.0
    }

    pub fn view_display(&self, sheet: &Sheet, view: &View) -> String {
        let mut seen: Vec<i64> = Vec::new();
        let mut current = Some(view);
        while let Some(v) = current {
            if seen.contains(&v.id) {
                break;
            }
            if !v.display.is_empty() {
                return v.display.clone();
            }
            seen.push(v.id);
            current = sheet.view(v.parent);
        }
        VISIBLE_ONLY.to_owned()
    }

    /// The base view a derived one ultimately takes its model from.
    pub fn view_model<'a>(&self, sheet: &'a Sheet, view: &'a View) -> Option<&'a View> {
        let mut seen: Vec<i64> = Vec::new();
        let mut current = Some(view);
        while let Some(v) = current {
            if seen.contains(&v.id) {
                break;
            }
            if v.kind == BASE {
                return Some(v);
            }
            seen.push(v.id);
            current = sheet.view(v.parent);
        }
        None
    }

    /// The next free label letter for a section or detail, across sheets.
    pub fn next_letter(&self) -> String {
        let used: Vec<&str> = self
            .sheets
            .iter()
            .flat_map(|s| s.views.iter())
            .filter(|v| !v.letter.is_empty())
            .map(|v| v.letter.as_str())
            .collect();
        ('A'..='Z')
            .map(|c| c.to_string())
            .find(|c| !used.contains(&c.as_str()))
            .unwrap_or_else(|| "A".to_owned())
    }

    /// The item number a balloon should be showing: read from whichever parts list on the sheet
    /// counts its component.
    pub fn balloon_number(&self, sheet: &Sheet, note: &Annotation) -> i64 {
        if note.kind != BALLOON || note.component.is_empty() {
            return note.item;
        }
        for table in &sheet.parts_lists {
            if let Some(row) = table.rows.iter().find(|r| r.key == note.component) {
                return row.item;
            }
        }
        note.item
    }

    /// Every base view's model, once each, in order.
    pub fn components(&self) -> Vec<&ComponentRef> {
        let mut out: Vec<&ComponentRef> = Vec::new();
        for sheet in &self.sheets {
            for v in &sheet.views {
                if v.kind != BASE || v.reference.path.is_empty() {
                    continue;
                }
                if !out.iter().any(|r| r.path == v.reference.path) {
                    out.push(&v.reference);
                }
            }
        }
        out
    }

    /// Read the drawing from a document's model.
    pub fn from_model(model: &Map<String, Value>) -> Drawing {
        let data = Value::Object(model.clone());
        let mut d = Drawing::new();
        d.standard = text(&data, "standard", "ISO");
        d.properties = data
            .get("properties")
            .and_then(Value::as_object)
            .map(|o| o.iter().map(|(k, v)| (k.clone(), py_str(v))).collect())
            .unwrap_or_default();
        d.styles = default_styles();
        if let Some(o) = data.get("styles").and_then(Value::as_object) {
            for (k, v) in o {
                d.styles.insert(k.clone(), Style::from_json(v));
            }
        }
        let resources = data.get("resources").cloned().unwrap_or(json!({}));
        let borders: IndexMap<String, Border> = resources
            .get("borders")
            .and_then(Value::as_object)
            .map(|o| {
                o.iter()
                    .map(|(k, v)| (k.clone(), Border::from_json(v)))
                    .collect()
            })
            .unwrap_or_default();
        if !borders.is_empty() {
            d.borders = borders;
        }
        let blocks: IndexMap<String, TitleBlock> = resources
            .get("title_blocks")
            .and_then(Value::as_object)
            .map(|o| {
                o.iter()
                    .map(|(k, v)| (k.clone(), TitleBlock::from_json(v)))
                    .collect()
            })
            .unwrap_or_default();
        if !blocks.is_empty() {
            d.title_blocks = blocks;
        }
        d.resources_extra = extra_of(&resources, &["borders", "title_blocks"]);

        d.sheets = objects(&data, "sheets")
            .iter()
            .map(Sheet::from_json)
            .collect();
        if d.sheets.is_empty() {
            d.add_sheet("A3", LANDSCAPE, "");
        }
        let active = int(&data, "active_sheet", 0);
        d.active_sheet = if active != 0 { active } else { d.sheets[0].id };
        d.hashes = data
            .get("hashes")
            .and_then(Value::as_object)
            .map(|o| o.iter().map(|(k, v)| (k.clone(), py_str(v))).collect())
            .unwrap_or_default();

        let mut known = vec![0_i64];
        for s in &d.sheets {
            known.push(s.id);
            known.extend(s.views.iter().map(|v| v.id));
            known.extend(s.annotations.iter().map(|a| a.id));
            known.extend(s.tables.iter().map(|t| t.id));
        }
        d.next_id = int(&data, "next_id", 1).max(known.iter().max().copied().unwrap_or(0) + 1);
        d
    }

    /// Write the drawing into a model, over what is there: units, parameters, rules, material
    /// and whatever a newer version added are left alone.
    pub fn write_into(&self, model: &mut Map<String, Value>) {
        model.insert("standard".into(), json!(self.standard));
        model.insert("properties".into(), object(&self.properties));
        model.insert(
            "styles".into(),
            Value::Object(
                self.styles
                    .iter()
                    .map(|(k, s)| (k.clone(), s.to_json()))
                    .collect(),
            ),
        );
        let mut resources = Map::new();
        resources.insert(
            "borders".into(),
            Value::Object(
                self.borders
                    .iter()
                    .map(|(k, b)| (k.clone(), b.to_json()))
                    .collect(),
            ),
        );
        resources.insert(
            "title_blocks".into(),
            Value::Object(
                self.title_blocks
                    .iter()
                    .map(|(k, b)| (k.clone(), b.to_json()))
                    .collect(),
            ),
        );
        model.insert("resources".into(), finish(resources, &self.resources_extra));
        model.insert(
            "sheets".into(),
            Value::Array(self.sheets.iter().map(Sheet::to_json).collect()),
        );
        model.insert("active_sheet".into(), json!(self.active_sheet));
        model.insert("next_id".into(), json!(self.next_id));
        model.insert("hashes".into(), object(&self.hashes));
        model.insert(
            "components".into(),
            Value::Array(self.components().iter().map(|r| r.to_json()).collect()),
        );
    }
}
