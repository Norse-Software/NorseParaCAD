//! Surface appearances: what a part, a body or a single face is drawn like. The older colour
//! library in `materials` only knows a colour and a roughness; this one has the numbers a
//! viewport needs to shade a surface (gloss, metal, opacity, a procedural pattern), and the
//! `Surface` an assignment is made of, with the rule that says which one wins where.
//!
//! Nothing here touches geometry: a face is told apart by the part crate, and this module is
//! given what was found.

use serde::{Deserialize, Serialize};

/// A procedural pattern the viewport can draw without an image.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pattern {
    None,
    Brushed,
    WoodGrain,
    Checker,
    Noise,
}

impl Pattern {
    pub const ALL: [Pattern; 5] = [
        Pattern::None,
        Pattern::Brushed,
        Pattern::WoodGrain,
        Pattern::Checker,
        Pattern::Noise,
    ];

    /// The id written in files and command output.
    pub fn id(self) -> &'static str {
        match self {
            Pattern::None => "none",
            Pattern::Brushed => "brushed",
            Pattern::WoodGrain => "wood_grain",
            Pattern::Checker => "checker",
            Pattern::Noise => "noise",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SurfaceAppearance {
    pub name: &'static str,
    pub group: &'static str,
    pub colour: [u8; 3],
    /// 0 is dead matte, 1 a mirror.
    pub gloss: f64,
    /// 0 is a dielectric, 1 a bare metal.
    pub metallic: f64,
    /// 0 is invisible, 1 solid.
    pub opacity: f64,
    pub pattern: Pattern,
    /// Size of one repeat of the pattern in millimetres (0 when there is no pattern).
    pub pattern_scale_mm: f64,
}

/// One entry: `(name, group, colour)`, `(gloss, metallic, opacity)`, `(pattern, its size)`.
const fn a(
    (name, group, colour): (&'static str, &'static str, [u8; 3]),
    (gloss, metallic, opacity): (f64, f64, f64),
    (pattern, pattern_scale_mm): (Pattern, f64),
) -> SurfaceAppearance {
    SurfaceAppearance {
        name,
        group,
        colour,
        gloss,
        metallic,
        opacity,
        pattern,
        pattern_scale_mm,
    }
}

/// The size of a repeat of a pattern that was given no size.
pub const DEFAULT_PATTERN_MM: f64 = 20.0;

const NO: (Pattern, f64) = (Pattern::None, 0.0);
const BRUSHED: Pattern = Pattern::Brushed;
const WOOD: Pattern = Pattern::WoodGrain;
const SOLID: f64 = 1.0;

/// The groups, in the order they are shown.
pub const GROUPS: &[&str] = &[
    "Metal", "Plastic", "Wood", "Rubber", "Glass", "Stone", "Paint", "Pattern",
];

pub const SURFACE_APPEARANCES: &[SurfaceAppearance] = &[
    a(
        ("Brushed steel", "Metal", [169, 175, 181]),
        (0.45, 1.0, SOLID),
        (BRUSHED, 2.0),
    ),
    a(
        ("Polished steel", "Metal", [196, 202, 207]),
        (0.85, 1.0, SOLID),
        NO,
    ),
    a(
        ("Anodised aluminium", "Metal", [179, 184, 190]),
        (0.55, 1.0, SOLID),
        (BRUSHED, 3.0),
    ),
    a(("Copper", "Metal", [184, 115, 51]), (0.7, 1.0, SOLID), NO),
    a(("Brass", "Metal", [201, 169, 75]), (0.7, 1.0, SOLID), NO),
    a(("Chrome", "Metal", [223, 227, 230]), (0.97, 1.0, SOLID), NO),
    a(
        ("Matte black plastic", "Plastic", [28, 28, 30]),
        (0.15, 0.0, SOLID),
        NO,
    ),
    a(
        ("Glossy white plastic", "Plastic", [242, 242, 240]),
        (0.85, 0.0, SOLID),
        NO,
    ),
    a(
        ("ABS grey", "Plastic", [139, 143, 148]),
        (0.4, 0.0, SOLID),
        NO,
    ),
    a(
        ("Clear acrylic", "Plastic", [219, 233, 240]),
        (0.9, 0.0, 0.35),
        NO,
    ),
    a(
        ("Oak", "Wood", [185, 141, 85]),
        (0.3, 0.0, SOLID),
        (WOOD, 40.0),
    ),
    a(
        ("Walnut", "Wood", [92, 61, 41]),
        (0.35, 0.0, SOLID),
        (WOOD, 40.0),
    ),
    a(
        ("Pine", "Wood", [217, 181, 122]),
        (0.25, 0.0, SOLID),
        (WOOD, 30.0),
    ),
    a(
        ("Black rubber", "Rubber", [34, 34, 34]),
        (0.1, 0.0, SOLID),
        NO,
    ),
    a(
        ("Grey rubber", "Rubber", [110, 110, 112]),
        (0.12, 0.0, SOLID),
        NO,
    ),
    a(
        ("Clear glass", "Glass", [207, 230, 238]),
        (0.95, 0.0, 0.25),
        NO,
    ),
    a(
        ("Tinted glass", "Glass", [77, 107, 110]),
        (0.9, 0.0, 0.4),
        NO,
    ),
    a(
        ("Concrete", "Stone", [154, 152, 147]),
        (0.1, 0.0, SOLID),
        (Pattern::Noise, 30.0),
    ),
    a(
        ("Granite", "Stone", [107, 107, 110]),
        (0.5, 0.0, SOLID),
        (Pattern::Noise, 15.0),
    ),
    a(("Red paint", "Paint", [192, 38, 45]), (0.7, 0.0, SOLID), NO),
    a(
        ("Blue paint", "Paint", [31, 79, 163]),
        (0.7, 0.0, SOLID),
        NO,
    ),
    a(
        ("Green paint", "Paint", [46, 125, 70]),
        (0.7, 0.0, SOLID),
        NO,
    ),
    a(
        ("Yellow paint", "Paint", [229, 184, 28]),
        (0.7, 0.0, SOLID),
        NO,
    ),
    a(
        ("Checker grid", "Pattern", [235, 235, 235]),
        (0.3, 0.0, SOLID),
        (Pattern::Checker, 20.0),
    ),
];

pub fn surface_appearance(name: &str) -> Option<&'static SurfaceAppearance> {
    SURFACE_APPEARANCES.iter().find(|a| a.name == name)
}

pub const PROJECTIONS: [&str; 3] = ["planar", "box", "cylindrical"];
pub const DEFAULT_PROJECTION: &str = "box";
pub const DEFAULT_SCALE_MM: f64 = 50.0;

fn default_projection() -> String {
    DEFAULT_PROJECTION.to_owned()
}
fn default_scale() -> f64 {
    DEFAULT_SCALE_MM
}

/// What is assigned to a body or a face. Every field is optional but the mapping ones, which
/// matter only when there is a texture.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Surface {
    #[serde(default)]
    pub appearance: Option<String>,
    #[serde(default)]
    pub colour: Option<[u8; 3]>,
    #[serde(default)]
    pub texture: Option<String>,
    #[serde(default = "default_projection")]
    pub projection: String,
    #[serde(default = "default_scale")]
    pub scale_mm: f64,
    #[serde(default)]
    pub rotation_deg: f64,
    #[serde(default)]
    pub offset_mm: [f64; 2],
    #[serde(default)]
    pub opacity: Option<f64>,
    #[serde(default)]
    pub gloss: Option<f64>,
    /// A procedural pattern by id (see [`Pattern::id`]), drawn tinted by the colour: how a
    /// material of the user's own brings a brushed or wood look that no library entry has.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pattern: Option<String>,
    /// Size of one repeat of `pattern` in millimetres.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pattern_scale_mm: Option<f64>,
}

impl Default for Surface {
    fn default() -> Self {
        Surface {
            appearance: None,
            colour: None,
            texture: None,
            projection: default_projection(),
            scale_mm: DEFAULT_SCALE_MM,
            rotation_deg: 0.0,
            offset_mm: [0.0, 0.0],
            opacity: None,
            gloss: None,
            pattern: None,
            pattern_scale_mm: None,
        }
    }
}

impl Pattern {
    /// The pattern with this id.
    pub fn from_id(id: &str) -> Option<Pattern> {
        Pattern::ALL.into_iter().find(|p| p.id() == id)
    }
}

impl Surface {
    /// Whether it says anything about the look (the mapping fields alone say nothing).
    pub fn says_something(&self) -> bool {
        self.appearance.is_some()
            || self.colour.is_some()
            || self.texture.is_some()
            || self.opacity.is_some()
            || self.gloss.is_some()
            || self.pattern.is_some()
    }

    /// Why it cannot be used, in a sentence for the person, or `None`. `has_texture` tells
    /// whether a texture name exists in the part.
    pub fn problem(&self, has_texture: impl Fn(&str) -> bool) -> Option<String> {
        if let Some(n) = &self.appearance
            && surface_appearance(n).is_none()
        {
            return Some(format!(
                "`{n}` is not in the appearance library (see appearance.list)."
            ));
        }
        if let Some(t) = &self.texture
            && !has_texture(t)
        {
            return Some(format!(
                "The part has no texture called `{t}` (see texture.list, or import one with part.import_texture)."
            ));
        }
        if !PROJECTIONS.contains(&self.projection.as_str()) {
            return Some(format!(
                "The projection `{}` is not one of planar, box or cylindrical.",
                self.projection
            ));
        }
        if !(self.scale_mm.is_finite() && self.scale_mm > 0.0) {
            return Some("The texture size scale_mm must be a number above 0.".to_owned());
        }
        if !self.rotation_deg.is_finite() || self.offset_mm.iter().any(|v| !v.is_finite()) {
            return Some("rotation_deg and offset_mm must be finite numbers.".to_owned());
        }
        if let Some(p) = &self.pattern
            && Pattern::from_id(p).is_none()
        {
            return Some(format!(
                "`{p}` is not a pattern (none, brushed, wood_grain, checker or noise)."
            ));
        }
        if let Some(v) = self.pattern_scale_mm
            && !(v.is_finite() && v > 0.0)
        {
            return Some("The pattern size pattern_scale_mm must be a number above 0.".to_owned());
        }
        for (what, v) in [("opacity", self.opacity), ("gloss", self.gloss)] {
            if let Some(v) = v
                && !(0.0..=1.0).contains(&v)
            {
                return Some(format!("The {what} must be between 0 and 1, not {v}."));
            }
        }
        None
    }
}

/// Where the winning look of a face came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Face,
    Body,
    Part,
    Default,
}

impl Source {
    pub fn id(self) -> &'static str {
        match self {
            Source::Face => "face",
            Source::Body => "body",
            Source::Part => "part",
            Source::Default => "default",
        }
    }
}

/// The look a face is finally drawn with.
#[derive(Debug, Clone, PartialEq)]
pub struct Effective {
    pub appearance: Option<String>,
    /// `None`: the viewer picks a colour per body.
    pub colour: Option<[u8; 3]>,
    pub gloss: f64,
    pub metallic: f64,
    pub opacity: f64,
    pub pattern: Pattern,
    pub pattern_scale_mm: f64,
    pub texture: Option<String>,
    pub projection: String,
    pub scale_mm: f64,
    pub rotation_deg: f64,
    pub offset_mm: [f64; 2],
    /// The strongest layer that said anything.
    pub source: Source,
}

/// What the part itself says (its `appearance` and material), as the lowest layer.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PartLook {
    pub colour: Option<[u8; 3]>,
    pub gloss: Option<f64>,
    pub metallic: Option<f64>,
    pub opacity: Option<f64>,
    /// A procedural pattern of the part's material (the lowest layer, like the colour).
    pub pattern: Option<(Pattern, f64)>,
}

/// The look of a face: the part's own look, then the body's surface, then the face's, each
/// field taken from the highest layer that gives it. A layer that gives an appearance or a
/// colour but no texture takes the texture of the layers below away (a painted face on a
/// textured body is painted, not painted over a texture). The texture's mapping comes from the
/// layer the texture came from.
pub fn effective(part: &PartLook, body: Option<&Surface>, face: Option<&Surface>) -> Effective {
    let mut e = Effective {
        appearance: None,
        colour: part.colour,
        gloss: part.gloss.unwrap_or(0.4),
        metallic: part.metallic.unwrap_or(0.0),
        opacity: part.opacity.unwrap_or(1.0),
        pattern: part.pattern.map_or(Pattern::None, |p| p.0),
        pattern_scale_mm: part.pattern.map_or(0.0, |p| p.1),
        texture: None,
        projection: default_projection(),
        scale_mm: DEFAULT_SCALE_MM,
        rotation_deg: 0.0,
        offset_mm: [0.0, 0.0],
        source: if part.colour.is_some() {
            Source::Part
        } else {
            Source::Default
        },
    };
    for (layer, source) in [(body, Source::Body), (face, Source::Face)] {
        let Some(s) = layer.filter(|s| s.says_something()) else {
            continue;
        };
        e.source = source;
        if s.appearance.is_some() || s.colour.is_some() {
            e.texture = None;
            e.pattern = Pattern::None;
            e.pattern_scale_mm = 0.0;
        }
        if let Some(lib) = s.appearance.as_deref().and_then(surface_appearance) {
            e.appearance = Some(lib.name.to_owned());
            e.colour = Some(lib.colour);
            e.gloss = lib.gloss;
            e.metallic = lib.metallic;
            e.opacity = lib.opacity;
            e.pattern = lib.pattern;
            e.pattern_scale_mm = lib.pattern_scale_mm;
        }
        if let Some(c) = s.colour {
            e.colour = Some(c);
        }
        if let Some(p) = s.pattern.as_deref().and_then(Pattern::from_id) {
            e.pattern = p;
            e.pattern_scale_mm = match p {
                Pattern::None => 0.0,
                _ => s.pattern_scale_mm.unwrap_or(DEFAULT_PATTERN_MM),
            };
            e.texture = None;
        }
        if let Some(v) = s.opacity {
            e.opacity = v;
        }
        if let Some(v) = s.gloss {
            e.gloss = v;
        }
        if let Some(t) = &s.texture {
            e.texture = Some(t.clone());
            e.projection = s.projection.clone();
            e.scale_mm = s.scale_mm;
            e.rotation_deg = s.rotation_deg;
            e.offset_mm = s.offset_mm;
        }
    }
    e
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s() -> Surface {
        Surface::default()
    }

    #[test]
    fn face_beats_body_beats_part() {
        let part = PartLook {
            colour: Some([1, 2, 3]),
            ..Default::default()
        };
        let body = Surface {
            colour: Some([10, 20, 30]),
            ..s()
        };
        let face = Surface {
            colour: Some([100, 110, 120]),
            ..s()
        };
        let none = effective(&part, None, None);
        assert_eq!((none.colour, none.source), (Some([1, 2, 3]), Source::Part));
        let b = effective(&part, Some(&body), None);
        assert_eq!((b.colour, b.source), (Some([10, 20, 30]), Source::Body));
        let f = effective(&part, Some(&body), Some(&face));
        assert_eq!((f.colour, f.source), (Some([100, 110, 120]), Source::Face));
    }

    #[test]
    fn nothing_said_anywhere_is_the_default() {
        let e = effective(&PartLook::default(), None, None);
        assert_eq!(
            (e.colour, e.source, e.opacity),
            (None, Source::Default, 1.0)
        );
    }

    #[test]
    fn fields_are_taken_one_by_one() {
        let body = Surface {
            appearance: Some("Copper".into()),
            ..s()
        };
        let face = Surface {
            gloss: Some(0.2),
            ..s()
        };
        let e = effective(&PartLook::default(), Some(&body), Some(&face));
        assert_eq!(e.colour, Some([184, 115, 51]));
        assert_eq!((e.gloss, e.metallic), (0.2, 1.0));
        assert_eq!(e.source, Source::Face);
    }

    #[test]
    fn an_empty_surface_changes_nothing() {
        let body = Surface {
            colour: Some([9, 9, 9]),
            ..s()
        };
        let e = effective(&PartLook::default(), Some(&body), Some(&s()));
        assert_eq!((e.colour, e.source), (Some([9, 9, 9]), Source::Body));
    }

    #[test]
    fn a_colour_on_a_face_takes_the_bodys_texture_away_but_a_texture_keeps_the_colour() {
        let body = Surface {
            texture: Some("t".into()),
            scale_mm: 10.0,
            ..s()
        };
        let paint = Surface {
            colour: Some([5, 5, 5]),
            ..s()
        };
        let e = effective(&PartLook::default(), Some(&body), Some(&paint));
        assert_eq!(e.texture, None);
        let tex = Surface {
            texture: Some("u".into()),
            scale_mm: 77.0,
            rotation_deg: 15.0,
            projection: "planar".into(),
            ..s()
        };
        let base = Surface {
            colour: Some([7, 7, 7]),
            ..s()
        };
        let e = effective(&PartLook::default(), Some(&base), Some(&tex));
        assert_eq!(e.colour, Some([7, 7, 7]));
        assert_eq!(e.texture.as_deref(), Some("u"));
        assert_eq!(
            (e.scale_mm, e.rotation_deg, e.projection.as_str()),
            (77.0, 15.0, "planar")
        );
        let e = effective(&PartLook::default(), Some(&body), None);
        assert_eq!(
            e.scale_mm, 10.0,
            "the mapping of the layer the texture is from"
        );
    }

    #[test]
    fn explicit_opacity_beats_the_library_one() {
        let face = Surface {
            appearance: Some("Clear glass".into()),
            opacity: Some(0.8),
            ..s()
        };
        assert_eq!(
            effective(&PartLook::default(), None, Some(&face)).opacity,
            0.8
        );
        let face = Surface {
            appearance: Some("Clear glass".into()),
            ..s()
        };
        assert_eq!(
            effective(&PartLook::default(), None, Some(&face)).opacity,
            0.25
        );
    }

    #[test]
    fn problems_are_said_in_english() {
        let ok = |_: &str| true;
        let none = |_: &str| false;
        assert!(s().problem(ok).is_none());
        let bad = Surface {
            appearance: Some("Gold".into()),
            ..s()
        };
        assert!(bad.problem(ok).unwrap().contains("appearance library"));
        let bad = Surface {
            texture: Some("x".into()),
            ..s()
        };
        assert!(bad.problem(none).unwrap().contains("no texture called `x`"));
        let bad = Surface {
            projection: "sphere".into(),
            ..s()
        };
        assert!(bad.problem(ok).unwrap().contains("projection"));
        let bad = Surface {
            scale_mm: 0.0,
            ..s()
        };
        assert!(bad.problem(ok).unwrap().contains("scale_mm"));
        let bad = Surface {
            gloss: Some(1.5),
            ..s()
        };
        assert!(bad.problem(ok).unwrap().contains("gloss"));
        for v in [0.0, 1.0] {
            let fine = Surface {
                gloss: Some(v),
                opacity: Some(v),
                ..s()
            };
            assert!(fine.problem(ok).is_none());
        }
    }
}
