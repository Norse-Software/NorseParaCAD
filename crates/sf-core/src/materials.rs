//! Materials and appearances, kept apart on purpose, as in the old program. A material is what a
//! part *is*: its density, and what it would do under load. An appearance is what it *looks like*.
//! The two do not line up one to one: ABS is one material and comes in white, black and natural.
//! So a material only *names* a default appearance, a part can take that or override it, and
//! overriding it changes not one gram.

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Appearance {
    pub name: &'static str,
    pub category: &'static str,
    /// `#rrggbb`.
    pub colour: &'static str,
    /// 0 is a dead matte surface, 1 a mirror.
    pub roughness: f64,
    pub metallic: bool,
    pub opacity: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Material {
    pub name: &'static str,
    pub category: &'static str,
    /// g/cm3: what a workshop quotes, so mass in grams is volume in cm3 times it.
    pub density: f64,
    /// The appearance it comes in.
    pub appearance: &'static str,
    /// GPa.
    pub youngs_modulus: f64,
    pub poisson_ratio: f64,
    /// MPa.
    pub yield_strength: f64,
    pub tensile_strength: f64,
    /// 1e-6 / K.
    pub thermal_expansion: f64,
    pub notes: &'static str,
}

pub use crate::materials_data::{APPEARANCES, MATERIALS};

/// What a part with nothing said is made of: a density of 1, so that mass in grams is volume in cm3.
pub const DEFAULT_DENSITY: f64 = 1.0;

/// The colour of a plain `#rrggbb` (lower case), or nothing if the text is anything else.
pub fn plain_colour(text: &str) -> Option<String> {
    let t = text.trim();
    (t.len() == 7 && t.starts_with('#') && t[1..].chars().all(|c| c.is_ascii_hexdigit()))
        .then(|| t.to_ascii_lowercase())
}

pub fn material(name: &str) -> Option<&'static Material> {
    MATERIALS.iter().find(|m| m.name == name)
}

pub fn appearance(name: &str) -> Option<&'static Appearance> {
    APPEARANCES.iter().find(|a| a.name == name)
}

/// Grams, from a volume in cubic millimetres.
pub fn mass_of(volume_mm3: f64, density: f64) -> f64 {
    volume_mm3 / 1000.0 * density
}

/// The colour a part is drawn in: the colour its `appearance` says (a `#rrggbb` as it is, or a name
/// in the library), or when it says nothing, the one its material comes in. `None` for a part that
/// has said nothing and is made of nothing in particular, which is drawn in a colour per body.
pub fn colour_of(material_name: &str, appearance_text: &str) -> Option<[u8; 3]> {
    let parse = |hex: &str| -> Option<[u8; 3]> {
        let h = plain_colour(hex)?;
        let v = u32::from_str_radix(&h[1..], 16).ok()?;
        Some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
    };
    if let Some(c) = parse(appearance_text) {
        return Some(c);
    }
    if let Some(a) = appearance(appearance_text.trim()) {
        return parse(a.colour);
    }
    if appearance_text.trim().is_empty() && material_name != "Generic" {
        let a = appearance(material(material_name)?.appearance)?;
        return parse(a.colour);
    }
    None
}
