//! Drawing standards and styles: the named standards (ISO, ANSI, DIN) with the line widths, line
//! types, text heights, arrows and dimension defaults each asks for; the user's own style sets
//! saved to disk; and drawing templates (sheet size, frame, title block with fields bound to
//! properties, standard and styles) made from a sheet and used again.
//!
//! The numbers come from the standards' tables:
//!
//! * ISO 128-20 line widths go up by the square root of two (0.13, 0.18, 0.25, 0.35, 0.5, 0.7,
//!   1, 1.4, 2 mm), a thick line twice as wide as a thin one; the line elements are multiples of
//!   the line width d: a dash 12 d, a gap 3 d, a long dash 24 d, a dot 0.5 d.
//! * ISO 128-24 / DIN ISO 128-24 line group 0.5: thick 0.5, thin 0.25, lettering 3.5.
//! * ISO 3098 text heights go up by the square root of two as well (1.8, 2.5, 3.5, 5, 7, 10, 14,
//!   20 mm); the stroke of lettering type B is a tenth of its height.
//! * ISO 5457: the frame is drawn at least 0.7 wide.
//! * ASME Y14.2 (ANSI): thick 0.6, thin 0.3; hidden dashes 3 long with gaps of 1; centre lines a
//!   long dash of 20, a short dash of 3, gaps of 1.5; lettering 3 (0.12 in), titles and view
//!   letters 6 (0.24 in); arrowheads three times as long as they are wide, 3 long.
//! * DIN 406-11: filled arrowheads with an opening of 15 degrees, about ten line widths long; a
//!   decimal comma.
//!
//! The pen of the drawing keeps a dash pattern as multiples of the line width (see
//! [`crate::scene::Pen`]); an ISO pattern is that already, an ANSI pattern in millimetres is
//! divided by the width of the style that draws it.

use std::path::{Path, PathBuf};

use indexmap::IndexMap;
use serde_json::{Map, Value, json};

use crate::fields::REST_ROUGHNESS;
use crate::model::{
    Border, Caption, Drawing, PROPERTY_KEYS, Sheet, Style, TitleBlock, default_styles,
};
use crate::scene::Pt;

/// The standards a drawing can follow.
pub const STANDARDS: [&str; 3] = ["ISO", "ANSI", "DIN"];

/// The line types a style can draw with.
pub const LINE_TYPES: [&str; 5] = ["continuous", "dashed", "chain", "double_chain", "dotted"];

/// The arrowheads a dimension can end in (ISO 129-1): closed and filled, closed and open, open
/// (two strokes at 90 degrees), an oblique stroke, a dot.
pub const ARROWS: [&str; 5] = ["filled", "open", "open90", "oblique", "dot"];

/// How much longer than a style's `arrow_size` the arrowhead of a dimension is drawn (the
/// painter's own factor): a standard's arrow length is kept as `length / DIMENSION_ARROW`.
pub const DIMENSION_ARROW: f64 = 1.4;

/// The roles of the styles of a drawing, in the order they are shown, with a name for people.
pub const ROLES: [(&str, &str); 10] = [
    ("visible", "Visible edges"),
    ("hidden", "Hidden edges"),
    ("outline", "Outlines"),
    ("smooth", "Tangent edges and threads"),
    ("centre", "Centre lines"),
    ("dimension", "Dimensions"),
    ("text", "Notes and text"),
    ("border", "Frame"),
    ("section", "Section lines"),
    ("hatch", "Hatching"),
];

/// The format names written in the files.
pub const STYLE_FORMAT: &str = "norse-paracad-drawing-style";
pub const TEMPLATE_FORMAT: &str = "norse-paracad-drawing-template";
/// The file extensions.
pub const STYLE_EXT: &str = "npcstyle";
pub const TEMPLATE_EXT: &str = "npcdwt";

/// One named drawing standard.
#[derive(Debug, Clone, PartialEq)]
pub struct Standard {
    pub name: &'static str,
    /// The documents its numbers come from.
    pub source: &'static str,
    /// `first` or `third` angle projection.
    pub angle: &'static str,
    /// The pen widths it allows, in millimetres.
    pub line_widths: &'static [f64],
    /// The text heights it allows, in millimetres.
    pub text_heights: &'static [f64],
    pub thick: f64,
    pub thin: f64,
    pub border: f64,
    /// The stroke of lettering.
    pub lettering: f64,
    /// Notes and general text.
    pub text_height: f64,
    /// The figures of a dimension.
    pub dimension_text: f64,
    /// Section and view letters.
    pub label_text: f64,
    /// The title in a title block.
    pub title_text: f64,
    /// Arrowhead of a dimension.
    pub arrow: &'static str,
    pub arrow_length: f64,
    /// The arrowhead's opening, in degrees.
    pub arrow_angle: f64,
    pub decimal_separator: &'static str,
    /// The line type of a section's cutting-plane line.
    pub cutting_plane: &'static str,
}

const ISO_WIDTHS: &[f64] = &[0.13, 0.18, 0.25, 0.35, 0.5, 0.7, 1.0, 1.4, 2.0];
const ISO_HEIGHTS: &[f64] = &[1.8, 2.5, 3.5, 5.0, 7.0, 10.0, 14.0, 20.0];
const ANSI_WIDTHS: &[f64] = &[0.3, 0.6];
const ANSI_HEIGHTS: &[f64] = &[3.0, 5.0, 6.0, 7.0];

/// The standard of a name (`ISO`, `ANSI`, `DIN`; any case).
pub fn standard(name: &str) -> Option<Standard> {
    let iso = Standard {
        name: "ISO",
        source: "ISO 128-20, ISO 128-24 (line group 0.5), ISO 3098, ISO 129-1, ISO 5457",
        angle: crate::model::FIRST_ANGLE,
        line_widths: ISO_WIDTHS,
        text_heights: ISO_HEIGHTS,
        thick: 0.5,
        thin: 0.25,
        border: 0.7,
        lettering: 0.35,
        text_height: 3.5,
        dimension_text: 3.5,
        label_text: 5.0,
        title_text: 7.0,
        arrow: "filled",
        arrow_length: 3.5,
        arrow_angle: 30.0,
        decimal_separator: ".",
        cutting_plane: "chain",
    };
    match name.to_ascii_uppercase().as_str() {
        "ISO" => Some(iso),
        "DIN" => Some(Standard {
            name: "DIN",
            source: "DIN EN ISO 128-20, DIN ISO 128-24 (line group 0.5), DIN EN ISO 3098, DIN 406-11",
            arrow_length: 2.5,
            arrow_angle: 15.0,
            decimal_separator: ",",
            ..iso
        }),
        "ANSI" => Some(Standard {
            name: "ANSI",
            source: "ASME Y14.2 (lines and lettering), ASME Y14.5 (dimensions)",
            angle: crate::model::THIRD_ANGLE,
            line_widths: ANSI_WIDTHS,
            text_heights: ANSI_HEIGHTS,
            thick: 0.6,
            thin: 0.3,
            border: 0.6,
            lettering: 0.3,
            text_height: 3.0,
            dimension_text: 3.0,
            label_text: 6.0,
            title_text: 6.0,
            arrow: "filled",
            arrow_length: 3.0,
            // three times as long as wide: 2 atan(1/6)
            arrow_angle: 2.0 * (1.0_f64 / 6.0).atan().to_degrees(),
            decimal_separator: ".",
            cutting_plane: "double_chain",
        }),
        _ => None,
    }
}

/// Whether a name is one of the standards.
pub fn is_standard(name: &str) -> bool {
    standard(name).is_some()
}

/// The dash pattern of a line type as multiples of the line width, the way the pen keeps it.
/// ISO and DIN give the elements as multiples of the width already (ISO 128-20); ANSI gives them
/// in millimetres, which are divided by the width the line is drawn with.
pub fn dash(base: &str, line_type: &str, width: f64) -> Vec<f64> {
    let ansi = base.eq_ignore_ascii_case("ANSI");
    let mm: &[f64] = match (ansi, line_type) {
        (_, "continuous") => &[],
        (false, "dashed") => &[12.0, 3.0],
        (false, "chain") => &[24.0, 3.0, 0.5, 3.0],
        (false, "double_chain") => &[24.0, 3.0, 0.5, 3.0, 0.5, 3.0],
        (false, "dotted") => &[0.5, 3.0],
        (true, "dashed") => &[3.0, 1.0],
        (true, "chain") => &[20.0, 1.5, 3.0, 1.5],
        (true, "double_chain") => &[20.0, 1.5, 3.0, 1.5, 3.0, 1.5],
        (true, "dotted") => &[0.5, 1.5],
        _ => &[],
    };
    if ansi && width > 0.0 {
        mm.iter().map(|x| x / width).collect()
    } else {
        mm.to_vec()
    }
}

/// The line type a style says it draws with, if it says.
pub fn line_type_of(style: &Style) -> Option<&str> {
    style.extra.get("line_type").and_then(Value::as_str)
}

/// Give a style a line type: the name and the pattern for its width.
pub fn set_line_type(style: &mut Style, base: &str, line_type: &str) {
    style
        .extra
        .insert("line_type".into(), Value::String(line_type.to_owned()));
    style.extra.insert(
        "dash".into(),
        json!(dash(base, line_type, style.line_width)),
    );
}

/// The dash a pen draws with: the style's own pattern when it has a line type and the line is one
/// the drawing draws broken (`asked` not empty); what was asked otherwise, so a style that is
/// drawn solid in one place stays solid there.
pub fn style_dash(style: &Style, asked: Vec<f64>) -> Vec<f64> {
    if asked.is_empty() || line_type_of(style).is_none() {
        return asked;
    }
    style
        .extra
        .get("dash")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_f64).collect())
        .unwrap_or(asked)
}

/// The styles a standard makes, one for each of [`ROLES`].
pub fn styles_of(s: &Standard) -> IndexMap<String, Style> {
    let mut out = IndexMap::new();
    let arrow = s.arrow_length / DIMENSION_ARROW;
    // (role, width, line type, text height, colour)
    let rows: [(&str, f64, Option<&str>, f64, &str); 10] = [
        (
            "visible",
            s.thick,
            Some("continuous"),
            s.text_height,
            "#101010",
        ),
        ("hidden", s.thin, Some("dashed"), s.text_height, "#404040"),
        (
            "outline",
            s.thick,
            Some("continuous"),
            s.text_height,
            "#101010",
        ),
        // (tangent edges are thin and solid, hidden threads thin and dashed: the painter chooses)
        ("smooth", s.thin, None, s.text_height, "#606060"),
        ("centre", s.thin, Some("chain"), s.text_height, "#8a2020"),
        (
            "dimension",
            s.thin,
            Some("continuous"),
            s.dimension_text,
            "#101010",
        ),
        (
            "text",
            s.lettering,
            Some("continuous"),
            s.text_height,
            "#101010",
        ),
        (
            "border",
            s.border,
            Some("continuous"),
            s.text_height,
            "#101010",
        ),
        (
            "section",
            s.thick,
            Some(s.cutting_plane),
            s.label_text,
            "#101010",
        ),
        (
            "hatch",
            s.thin,
            Some("continuous"),
            s.text_height,
            "#101010",
        ),
    ];
    for (key, width, line_type, height, colour) in rows {
        let name = default_styles()
            .get(key)
            .map_or_else(|| key.to_owned(), |d| d.name.clone());
        let mut style = Style::new(&name, width, height, arrow, colour);
        if let Some(t) = line_type {
            set_line_type(&mut style, s.name, t);
        }
        if key == "dimension" {
            style.extra.insert("arrow".into(), json!(s.arrow));
            style
                .extra
                .insert("arrow_angle".into(), json!(s.arrow_angle));
            style
                .extra
                .insert("decimal_separator".into(), json!(s.decimal_separator));
        }
        out.insert(key.to_owned(), style);
    }
    out
}

/// Put a standard on a drawing: its name (and so its projection angle) and its styles.
pub fn apply_standard(d: &mut Drawing, s: &Standard) {
    d.standard = s.name.to_owned();
    let mut styles = default_styles();
    styles.extend(styles_of(s));
    d.styles = styles;
}

/// A standard as the answer of a command gives it.
pub fn standard_json(s: &Standard) -> Value {
    json!({
        "name": s.name, "source": s.source, "angle": s.angle,
        "line_widths": s.line_widths, "text_heights": s.text_heights,
        "thick": s.thick, "thin": s.thin, "border": s.border, "lettering": s.lettering,
        "text_height": s.text_height, "dimension_text": s.dimension_text,
        "label_text": s.label_text, "title_text": s.title_text,
        "arrow": s.arrow, "arrow_length": s.arrow_length, "arrow_angle": s.arrow_angle,
        "decimal_separator": s.decimal_separator,
        "line_types": LINE_TYPES.iter().map(|t| (t.to_string(), json!(dash(s.name, t, s.thin))))
            .collect::<Map<String, Value>>(),
        "styles": styles_json(&styles_of(s)),
    })
}

/// A drawing's styles as a JSON object, each with its arrow length as drawn.
pub fn styles_json(styles: &IndexMap<String, Style>) -> Value {
    Value::Object(
        styles
            .iter()
            .map(|(k, s)| {
                let mut v = s.to_json();
                v["arrow_length"] = json!(round3(s.arrow_size * DIMENSION_ARROW));
                (k.clone(), v)
            })
            .collect(),
    )
}

fn round3(x: f64) -> f64 {
    (x * 1000.0).round() / 1000.0
}

// ------------------------------------------------------------------ arrows and figures

/// What an arrowhead is drawn as, in device millimetres.
#[derive(Debug, Clone, PartialEq)]
pub enum ArrowShape {
    /// A closed triangle, filled or not.
    Closed { points: Vec<Pt>, filled: bool },
    /// Strokes.
    Strokes(Vec<(Pt, Pt)>),
    /// A filled dot.
    Dot { centre: Pt, radius: f64 },
}

/// The arrowhead of a drawing at `tip` pointing along (dx, dy), `size` long. A drawing that has
/// never been given an arrow keeps the head it always had (a filled triangle 0.64 of its length
/// wide).
pub fn arrow_shape(d: &Drawing, tip: Pt, dx: f64, dy: f64, size: f64) -> Option<ArrowShape> {
    let length = dx.hypot(dy);
    if length < 1e-9 {
        return None;
    }
    let (ux, uy) = (dx / length, dy / length);
    let dim = d.styles.get("dimension");
    let kind = dim
        .and_then(|s| s.extra.get("arrow"))
        .and_then(Value::as_str)
        .unwrap_or("filled");
    let half = dim
        .and_then(|s| s.extra.get("arrow_angle"))
        .and_then(Value::as_f64)
        .map_or(0.32, |a| (a.clamp(5.0, 150.0) / 2.0).to_radians().tan());
    let back = (tip.0 - ux * size, tip.1 - uy * size);
    let side = (-uy * size * half, ux * size * half);
    let left = (back.0 + side.0, back.1 + side.1);
    let right = (back.0 - side.0, back.1 - side.1);
    Some(match kind {
        "open" => ArrowShape::Closed {
            points: vec![tip, left, right],
            filled: false,
        },
        "open90" => {
            // two strokes at 45 degrees each side of the line
            let s = size * std::f64::consts::FRAC_1_SQRT_2;
            let b = (tip.0 - ux * s, tip.1 - uy * s);
            let o = (-uy * s, ux * s);
            ArrowShape::Strokes(vec![
                (tip, (b.0 + o.0, b.1 + o.1)),
                (tip, (b.0 - o.0, b.1 - o.1)),
            ])
        }
        "oblique" => {
            // a stroke through the tip at 45 degrees to the line, `size` long
            let h = size / 2.0 * std::f64::consts::FRAC_1_SQRT_2;
            let (ax, ay) = (ux - uy, uy + ux);
            ArrowShape::Strokes(vec![(
                (tip.0 - ax * h, tip.1 - ay * h),
                (tip.0 + ax * h, tip.1 + ay * h),
            )])
        }
        "dot" => ArrowShape::Dot {
            centre: tip,
            radius: size / 4.0,
        },
        _ => ArrowShape::Closed {
            points: vec![tip, left, right],
            filled: true,
        },
    })
}

/// A dimension's words with the drawing's decimal sign: a point between two digits becomes a
/// comma when the dimension style says so.
pub fn localise(d: &Drawing, mut c: Caption) -> Caption {
    let comma = d
        .styles
        .get("dimension")
        .and_then(|s| s.extra.get("decimal_separator"))
        .and_then(Value::as_str)
        == Some(",");
    if comma {
        c.main = decimal_comma(&c.main);
        c.stacked = c.stacked.iter().map(|t| decimal_comma(t)).collect();
    }
    c
}

/// Every point that stands between two digits, as a comma.
pub fn decimal_comma(t: &str) -> String {
    let chars: Vec<char> = t.chars().collect();
    let mut out = String::with_capacity(t.len());
    for (i, c) in chars.iter().enumerate() {
        let between = *c == '.'
            && i > 0
            && chars[i - 1].is_ascii_digit()
            && chars.get(i + 1).is_some_and(char::is_ascii_digit);
        out.push(if between { ',' } else { *c });
    }
    out
}

// ------------------------------------------------------------------ title block fields

/// Whether a title block field can ask for this property: one of the drawing's own keys, or any
/// property of the model (`Model.<name>`, see `sf_core::properties`).
pub fn bindable(key: &str) -> bool {
    if PROPERTY_KEYS.contains(&key) || key == REST_ROUGHNESS {
        return true;
    }
    key.strip_prefix("Model.")
        .is_some_and(|n| !n.trim().is_empty() && !n.contains(['{', '}']) && n.trim() == n)
}

// ------------------------------------------------------------------ the files

static FOLDER_OVERRIDE: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);

/// Use this folder for the user's styles and templates instead of the settings folder (a test,
/// so it does not touch a person's own); `None` goes back.
pub fn set_user_folder(folder: Option<PathBuf>) {
    if let Ok(mut o) = FOLDER_OVERRIDE.lock() {
        *o = folder;
    }
}

/// The folder the user's drawing styles (`styles`) or templates (`templates`) are kept in:
/// `drawing-styles` and `drawing-templates` in the settings folder.
pub fn user_folder(templates: bool) -> PathBuf {
    let sub = if templates {
        "drawing-templates"
    } else {
        "drawing-styles"
    };
    if let Ok(o) = FOLDER_OVERRIDE.lock()
        && let Some(p) = o.as_ref()
    {
        return p.join(sub);
    }
    sf_core::names::config_dir().join(sub)
}

/// A name as a file name: letters, digits, `-` and `_` kept, the rest `_`.
pub fn slug(name: &str) -> String {
    let s: String = name
        .trim()
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if s.is_empty() { "style".to_owned() } else { s }
}

/// A user's own set of styles: a standard to start from and the styles changed from it.
#[derive(Debug, Clone, PartialEq)]
pub struct StyleSet {
    pub name: String,
    pub description: String,
    /// The standard it is based on (its projection angle and patterns).
    pub base: String,
    pub styles: IndexMap<String, Style>,
}

impl StyleSet {
    pub fn to_json(&self) -> Value {
        json!({
            "format": STYLE_FORMAT, "version": 1, "name": self.name,
            "description": self.description, "base": self.base,
            "styles": Value::Object(self.styles.iter().map(|(k, s)| (k.clone(), s.to_json())).collect()),
        })
    }

    pub fn from_json(v: &Value) -> Result<StyleSet, String> {
        check_format(v, STYLE_FORMAT)?;
        let base = v["base"].as_str().unwrap_or("ISO").to_owned();
        if !is_standard(&base) {
            return Err(format!("its base `{base}` is not ISO, ANSI or DIN"));
        }
        let mut styles = default_styles();
        if let Some(o) = v["styles"].as_object() {
            for (k, s) in o {
                styles.insert(k.clone(), Style::from_json(s));
            }
        }
        Ok(StyleSet {
            name: name_of(v)?,
            description: v["description"].as_str().unwrap_or("").to_owned(),
            base,
            styles,
        })
    }
}

/// A drawing template: what a new sheet starts from.
#[derive(Debug, Clone, PartialEq)]
pub struct Template {
    pub name: String,
    pub description: String,
    pub standard: String,
    /// The style set the drawing had, "" for the standard's own.
    pub style_name: String,
    pub styles: IndexMap<String, Style>,
    pub size: String,
    pub orientation: String,
    pub custom: Vec<f64>,
    pub border: Option<Border>,
    pub title_block: Option<TitleBlock>,
    /// The drawing's properties the template fills in (Company, Author ...).
    pub properties: IndexMap<String, String>,
}

impl Template {
    /// A template of a sheet of a drawing: its paper, frame and title block, and the drawing's
    /// standard and styles. With `keep` the drawing's Company and Author go with it.
    pub fn of_sheet(
        d: &Drawing,
        sheet: &Sheet,
        name: &str,
        style_name: &str,
        keep: bool,
    ) -> Template {
        let mut properties = IndexMap::new();
        if keep {
            for k in ["Company", "Author"] {
                if let Some(v) = d.properties.get(k).filter(|v| !v.is_empty()) {
                    properties.insert(k.to_owned(), v.clone());
                }
            }
        }
        Template {
            name: name.to_owned(),
            description: String::new(),
            standard: d.standard.clone(),
            style_name: style_name.to_owned(),
            styles: d.styles.clone(),
            size: sheet.size.clone(),
            orientation: sheet.orientation.clone(),
            custom: sheet.custom.clone(),
            border: d.borders.get(&sheet.border).cloned(),
            title_block: d.title_blocks.get(&sheet.title_block).cloned(),
            properties,
        }
    }

    /// Put the template on a sheet of a drawing: the paper, the frame and title block (kept in the
    /// drawing under the template's name), the properties the drawing has left empty and, with
    /// `styles`, the standard and styles.
    pub fn apply(&self, d: &mut Drawing, at: usize, styles: bool) {
        let border = match &self.border {
            Some(b) => {
                let mut b = b.clone();
                b.name = self.name.clone();
                d.borders.insert(self.name.clone(), b);
                self.name.clone()
            }
            None => String::new(),
        };
        let block = match &self.title_block {
            Some(t) => {
                let mut t = t.clone();
                t.name = self.name.clone();
                d.title_blocks.insert(self.name.clone(), t);
                self.name.clone()
            }
            None => String::new(),
        };
        if let Some(s) = d.sheets.get_mut(at) {
            s.size = self.size.clone();
            s.orientation = self.orientation.clone();
            s.custom = self.custom.clone();
            s.border = border;
            s.title_block = block;
        }
        for (k, v) in &self.properties {
            let empty = d.properties.get(k).is_none_or(String::is_empty);
            if empty {
                d.properties.insert(k.clone(), v.clone());
            }
        }
        if styles {
            d.standard = self.standard.clone();
            let mut all = default_styles();
            all.extend(self.styles.clone());
            d.styles = all;
        }
    }

    pub fn to_json(&self) -> Value {
        json!({
            "format": TEMPLATE_FORMAT, "version": 1, "name": self.name,
            "description": self.description, "standard": self.standard,
            "style_name": self.style_name,
            "styles": Value::Object(self.styles.iter().map(|(k, s)| (k.clone(), s.to_json())).collect()),
            "sheet": {"size": self.size, "orientation": self.orientation, "custom": self.custom},
            "border": self.border.as_ref().map_or(Value::Null, Border::to_json),
            "title_block": self.title_block.as_ref().map_or(Value::Null, TitleBlock::to_json),
            "properties": Value::Object(self.properties.iter().map(|(k, v)| (k.clone(), json!(v))).collect()),
        })
    }

    pub fn from_json(v: &Value) -> Result<Template, String> {
        check_format(v, TEMPLATE_FORMAT)?;
        let standard = v["standard"].as_str().unwrap_or("ISO").to_owned();
        if !is_standard(&standard) {
            return Err(format!("its standard `{standard}` is not ISO, ANSI or DIN"));
        }
        let size = v["sheet"]["size"].as_str().unwrap_or("A3").to_owned();
        let known = crate::layout::SHEET_SIZES
            .iter()
            .any(|(n, _, _)| *n == size)
            || size == "Custom";
        if !known {
            return Err(format!("its sheet size `{size}` is not one there is"));
        }
        let mut styles = default_styles();
        if let Some(o) = v["styles"].as_object() {
            for (k, s) in o {
                styles.insert(k.clone(), Style::from_json(s));
            }
        }
        let custom: Vec<f64> = v["sheet"]["custom"]
            .as_array()
            .map(|a| a.iter().filter_map(Value::as_f64).collect())
            .filter(|c: &Vec<f64>| c.len() == 2)
            .unwrap_or_else(|| vec![420.0, 297.0]);
        Ok(Template {
            name: name_of(v)?,
            description: v["description"].as_str().unwrap_or("").to_owned(),
            standard,
            style_name: v["style_name"].as_str().unwrap_or("").to_owned(),
            styles,
            size,
            orientation: v["sheet"]["orientation"]
                .as_str()
                .unwrap_or(crate::model::LANDSCAPE)
                .to_owned(),
            custom,
            border: v["border"]
                .is_object()
                .then(|| Border::from_json(&v["border"])),
            title_block: v["title_block"]
                .is_object()
                .then(|| TitleBlock::from_json(&v["title_block"])),
            properties: v["properties"]
                .as_object()
                .map(|o| {
                    o.iter()
                        .map(|(k, x)| (k.clone(), x.as_str().unwrap_or("").to_owned()))
                        .collect()
                })
                .unwrap_or_default(),
        })
    }
}

fn check_format(v: &Value, format: &str) -> Result<(), String> {
    if v["format"].as_str() != Some(format) {
        return Err(format!("it is not a `{format}` file"));
    }
    let version = v["version"].as_u64().unwrap_or(0);
    if version != 1 {
        return Err(format!(
            "it is version {version}; this program reads version 1"
        ));
    }
    Ok(())
}

fn name_of(v: &Value) -> Result<String, String> {
    v["name"]
        .as_str()
        .filter(|n| !n.trim().is_empty())
        .map(str::to_owned)
        .ok_or_else(|| "it has no name".to_owned())
}

/// Every file of one kind in a folder, read: the good ones by name, the others with why.
pub fn read_folder<T>(
    folder: &Path,
    ext: &str,
    read: fn(&Value) -> Result<T, String>,
) -> (Vec<(PathBuf, T)>, Vec<String>) {
    let mut good = Vec::new();
    let mut bad = Vec::new();
    let Ok(entries) = std::fs::read_dir(folder) else {
        return (good, bad);
    };
    let mut paths: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == ext))
        .collect();
    paths.sort();
    for p in paths {
        let text = std::fs::read_to_string(&p).unwrap_or_default();
        let parsed = serde_json::from_str::<Value>(&text)
            .map_err(|e| format!("it is not JSON ({e})"))
            .and_then(|v| read(&v));
        match parsed {
            Ok(t) => good.push((p, t)),
            Err(why) => bad.push(format!("{}: {why}", p.display())),
        }
    }
    (good, bad)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_point_between_digits_becomes_a_comma_and_no_other() {
        assert_eq!(decimal_comma("R12.5 x 3. A.B 0.25"), "R12,5 x 3. A.B 0,25");
    }

    #[test]
    fn model_properties_can_be_asked_for_by_name() {
        assert!(bindable("Model.Cost"));
        assert!(bindable("Sheet.Scale"));
        assert!(!bindable("Model."));
        assert!(!bindable("Model.{x}"));
        assert!(!bindable("Nothing.Here"));
    }
}
