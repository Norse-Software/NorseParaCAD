//! The materials and appearances a rule may name. The names, categories and densities of the
//! old program's built-in library (user libraries and the mechanical numbers are not here).

/// (name, category, density in g/cm3, the appearance it comes in)
pub const MATERIALS: [(&str, &str, f64, &str); 18] = [
    ("Generic", "Misc", 1.0, "Default"),
    ("Steel, Mild", "Metal", 7.85, "Steel, Mill Finish"),
    (
        "Steel, Stainless 304",
        "Metal",
        8.00,
        "Stainless, Semi-Polished",
    ),
    ("Aluminium 6061", "Metal", 2.70, "Aluminium, Anodised"),
    ("Brass", "Metal", 8.50, "Brass"),
    ("Copper", "Metal", 8.96, "Copper"),
    ("ABS", "Plastic", 1.04, "Plastic, White"),
    ("PLA", "Plastic", 1.24, "Plastic, Natural"),
    ("PETG", "Plastic", 1.27, "Plastic, Natural"),
    ("Nylon 6/6", "Plastic", 1.14, "Plastic, Natural"),
    ("POM (Acetal)", "Plastic", 1.41, "Plastic, Black"),
    ("Acrylic (PMMA)", "Plastic", 1.18, "Acrylic, Frosted"),
    ("Plywood, Birch", "Wood", 0.68, "Plywood, Birch"),
    ("MDF", "Wood", 0.75, "MDF"),
    ("Oak", "Wood", 0.74, "Oak"),
    ("Glass", "Glass", 2.50, "Glass, Clear"),
    ("Rubber, EPDM", "Rubber", 1.15, "Rubber, Black"),
    ("Concrete", "Stone", 2.40, "Concrete"),
];

pub const APPEARANCES: [&str; 30] = [
    "Default",
    "Steel, Polished",
    "Steel, Brushed",
    "Steel, Mill Finish",
    "Stainless, Semi-Polished",
    "Aluminium, Anodised",
    "Aluminium, Cast",
    "Brass",
    "Copper",
    "Galvanised",
    "Plastic, White",
    "Plastic, Black",
    "Plastic, Natural",
    "Plastic, Grey",
    "Plastic, Safety Orange",
    "Plastic, Matte Black",
    "Plywood, Birch",
    "Plywood, Sanded",
    "Oak",
    "MDF",
    "Paint, Matte Black",
    "Paint, Gloss White",
    "Powder Coat, Grey",
    "Powder Coat, RAL 3020",
    "Paint, Machine Yellow",
    "Paint, Machine Charcoal",
    "Glass, Clear",
    "Acrylic, Frosted",
    "Rubber, Black",
    "Concrete",
];

pub fn density_of(material: &str) -> Option<f64> {
    MATERIALS.iter().find(|m| m.0 == material).map(|m| m.2)
}

pub fn is_appearance(name: &str) -> bool {
    APPEARANCES.contains(&name)
}
