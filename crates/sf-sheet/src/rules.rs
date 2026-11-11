//! The sheet rules table: for each material its density and the K-factor to use for a small, a
//! middle and a large inner bend radius. The numbers are the usual workshop rules of thumb for
//! air bending (the neutral line lies nearer the inner surface for a sharp bend and nearer the
//! middle of the thickness for a wide one); a press brake's own table beats them.

/// One row of the table.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Material {
    /// The name the commands know it by, in lower case.
    pub name: &'static str,
    /// Density in kg per cubic metre.
    pub density: f64,
    /// The K-factor for a radius below the thickness.
    pub k_small: f64,
    /// The K-factor for a radius from the thickness up to three times it.
    pub k_middle: f64,
    /// The K-factor for a radius of three thicknesses or more.
    pub k_large: f64,
    /// The smallest inner radius that does not crack the sheet, as a multiple of the thickness.
    pub min_radius: f64,
    /// The bend relief a new flange of this material gets when it asks for the style's:
    /// `rectangular` or `round`.
    pub relief: &'static str,
    /// The width of that relief, as a multiple of the thickness.
    pub relief_width: f64,
    /// The depth of that relief into the plate, as a multiple of the thickness.
    pub relief_depth: f64,
}

/// The material a sheet without a material name is looked up under.
pub const DEFAULT_MATERIAL: &str = "steel";

pub const MATERIALS: &[Material] = &[
    Material {
        name: "steel",
        density: 7850.0,
        k_small: 0.33,
        k_middle: 0.40,
        k_large: 0.50,
        min_radius: 1.0,
        relief: "rectangular",
        relief_width: 1.0,
        relief_depth: 1.5,
    },
    Material {
        name: "stainless",
        density: 8000.0,
        k_small: 0.35,
        k_middle: 0.42,
        k_large: 0.50,
        min_radius: 1.5,
        relief: "round",
        relief_width: 1.5,
        relief_depth: 2.0,
    },
    Material {
        name: "aluminium",
        density: 2700.0,
        k_small: 0.30,
        k_middle: 0.38,
        k_large: 0.45,
        min_radius: 1.0,
        relief: "round",
        relief_width: 1.0,
        relief_depth: 1.5,
    },
    Material {
        name: "copper",
        density: 8960.0,
        k_small: 0.33,
        k_middle: 0.40,
        k_large: 0.50,
        min_radius: 0.5,
        relief: "rectangular",
        relief_width: 1.0,
        relief_depth: 1.5,
    },
    Material {
        name: "brass",
        density: 8500.0,
        k_small: 0.33,
        k_middle: 0.40,
        k_large: 0.50,
        min_radius: 0.5,
        relief: "rectangular",
        relief_width: 1.0,
        relief_depth: 1.5,
    },
];

/// The row of a material, by name (case does not matter).
pub fn material(name: &str) -> Option<&'static Material> {
    let want = name.trim().to_ascii_lowercase();
    MATERIALS.iter().find(|m| m.name == want)
}

/// The names the table knows, for a message.
pub fn material_names() -> String {
    MATERIALS
        .iter()
        .map(|m| m.name)
        .collect::<Vec<_>>()
        .join(", ")
}

impl Material {
    /// The K-factor for an inner bend radius in a sheet of this thickness.
    pub fn k_factor(&self, radius: f64, thickness: f64) -> f64 {
        if radius < thickness {
            self.k_small
        } else if radius < 3.0 * thickness {
            self.k_middle
        } else {
            self.k_large
        }
    }
}

/// A material's style: the numbers a new feature takes from the table when it is not given its
/// own. It starts as the material's row and can be changed for one part (`sheetmetal.style_set`).
#[derive(Debug, Clone, PartialEq)]
pub struct Style {
    pub material: String,
    pub density: f64,
    pub k_small: f64,
    pub k_middle: f64,
    pub k_large: f64,
    /// The smallest inner bend radius, as a multiple of the thickness.
    pub min_radius: f64,
    /// `rectangular` or `round`.
    pub relief: String,
    pub relief_width: f64,
    pub relief_depth: f64,
}

impl Style {
    /// The factory style of a material.
    pub fn of(row: &Material) -> Style {
        Style {
            material: row.name.to_owned(),
            density: row.density,
            k_small: row.k_small,
            k_middle: row.k_middle,
            k_large: row.k_large,
            min_radius: row.min_radius,
            relief: row.relief.to_owned(),
            relief_width: row.relief_width,
            relief_depth: row.relief_depth,
        }
    }

    /// The K-factor for an inner bend radius in a sheet of this thickness.
    pub fn k_factor(&self, radius: f64, thickness: f64) -> f64 {
        if radius < thickness {
            self.k_small
        } else if radius < 3.0 * thickness {
            self.k_middle
        } else {
            self.k_large
        }
    }

    /// The inner radius a bend gets when none is given: the thickness, or the smallest radius
    /// the material allows if that is larger.
    pub fn default_radius(&self, thickness: f64) -> f64 {
        thickness.max(self.min_radius * thickness)
    }

    /// The relief of the style for a sheet of this thickness: (kind, width, depth) in mm.
    pub fn relief_for(&self, thickness: f64) -> (&str, f64, f64) {
        (
            &self.relief,
            self.relief_width * thickness,
            self.relief_depth * thickness,
        )
    }

    /// Whether the numbers make sense; the reason if not.
    pub fn validate(&self) -> Result<(), String> {
        for (what, k) in [
            ("small-radius K-factor", self.k_small),
            ("middle-radius K-factor", self.k_middle),
            ("large-radius K-factor", self.k_large),
        ] {
            if !k.is_finite() || !(0.0..=0.5).contains(&k) {
                return Err(format!("the {what} must be from 0 to 0.5, got {k}"));
            }
        }
        if !self.min_radius.is_finite() || self.min_radius < 0.0 {
            return Err(format!(
                "the smallest bend radius (in thicknesses) must not be negative, got {}",
                self.min_radius
            ));
        }
        if self.relief != "rectangular" && self.relief != "round" {
            return Err(format!(
                "the relief of a style is `rectangular` or `round`, got `{}`",
                self.relief
            ));
        }
        if !self.relief_width.is_finite() || self.relief_width <= 0.0 {
            return Err(format!(
                "the relief width (in thicknesses) must be above 0, got {}",
                self.relief_width
            ));
        }
        if !self.relief_depth.is_finite() || self.relief_depth <= 0.0 {
            return Err(format!(
                "the relief depth (in thicknesses) must be above 0, got {}",
                self.relief_depth
            ));
        }
        if self.relief == "round" && self.relief_depth < self.relief_width / 2.0 {
            return Err(format!(
                "a round relief needs a depth ({}) of at least half its width ({})",
                self.relief_depth,
                self.relief_width / 2.0
            ));
        }
        Ok(())
    }
}
