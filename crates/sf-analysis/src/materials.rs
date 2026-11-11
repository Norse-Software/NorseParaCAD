//! Structural material data for the stress check (F17.0, values checked again in F17.3).
//!
//! The part's own material library (`sf_core::materials`) is generated from the old program's
//! table and keeps density, appearance and rounded strengths; it is not edited by hand. The
//! stress check needs more (units it can trust, the yield strength it divides by, whether a
//! material is brittle or printed in layers), so it keeps this table of its own, and each entry
//! names the library material it stands for (`part_material`) so that a part made of, say,
//! "Steel, Mild" is checked as S235 without anyone choosing again.
//!
//! Units: modulus and strengths in MPa (N/mm^2), density in g/cm^3.
//!
//! Every value is the conservative end of what the standards and the common hand-books give for
//! that material: the minimum strength (or the soft temper, or the thin product), and the
//! lower modulus (more deflection, a lower buckling load). Each entry keeps the plausible range
//! it was picked from ([`Plausible`]), what the choice was (`basis`) and what a person still has
//! to check against the documents (`verify`). The table is typed from memory of the standards
//! (EN 10025-2, EN 10088-2/-3, ASTM A240, EN 485-2, EN 755-2, ASTM B209, EN 1652, EN 12164,
//! ASTM B265, EN 1561) and of hand-book tables, not copied from the documents: a person must
//! compare it with them before it is relied on (release check list, item 8f).

/// The range of values the standards and hand-books give for a material, which the value in
/// the table lies in (a test holds it there).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Plausible {
    /// Young's modulus, MPa.
    pub youngs_modulus: (f64, f64),
    pub poisson_ratio: (f64, f64),
    /// Yield strength (0.2 % proof stress), MPa; for a brittle material its tensile strength.
    pub yield_strength: (f64, f64),
    pub ultimate_strength: (f64, f64),
    /// g/cm^3.
    pub density: (f64, f64),
}

/// One structural material.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Structural {
    pub name: &'static str,
    /// The material of the part library (`sf_core::materials`) this one is used for, if any.
    pub part_material: Option<&'static str>,
    pub category: &'static str,
    /// g/cm^3.
    pub density: f64,
    /// Young's modulus E, MPa.
    pub youngs_modulus: f64,
    pub poisson_ratio: f64,
    /// Yield strength (0.2 % proof stress), MPa. For a brittle material with no yield, its
    /// tensile strength: the safety factor is taken against that.
    pub yield_strength: f64,
    /// Ultimate tensile strength, MPa.
    pub ultimate_strength: f64,
    /// Breaks with little yielding first (cast iron), or is printed in layers that part
    /// before they yield: a sharp inside corner counts in the status.
    pub brittle: bool,
    /// Its strength depends on the direction (printed in layers): the values are isotropic and
    /// conservative.
    pub anisotropic: bool,
    pub note: &'static str,
    pub source: &'static str,
    /// The ranges the values were picked from.
    pub plausible: Plausible,
    /// Which end of the ranges was taken, and why.
    pub basis: &'static str,
    /// What a person should still check against the documents (empty: nothing beyond the
    /// general check of the table).
    pub verify: &'static str,
}

impl Structural {
    /// Shear modulus G = E / (2 (1 + nu)), MPa (isotropic).
    pub fn shear_modulus(&self) -> f64 {
        self.youngs_modulus / (2.0 * (1.0 + self.poisson_ratio))
    }
}

const PRINTED: &str = "Printed in layers: the part is weaker across the layers than along them (often about half). These are conservative isotropic values for full infill near the strength across the layers; treat any result as rough and print with the load along the layers.";

const PRINTED_VERIFY: &str = "Printed strength scatters widely with the printer, the temperature, the layer height and the infill; no standard gives it. Test a printed sample for anything that matters.";

pub const STRUCTURAL: &[Structural] = &[
    Structural {
        name: "Steel S235",
        part_material: Some("Steel, Mild"),
        category: "Steel",
        density: 7.85,
        youngs_modulus: 210_000.0,
        poisson_ratio: 0.3,
        yield_strength: 235.0,
        ultimate_strength: 360.0,
        brittle: false,
        anisotropic: false,
        note: "Structural steel; yield for thickness up to 16 mm (225 MPa up to 40 mm, 215 MPa up to 100 mm).",
        source: "EN 10025-2: ReH min 235 MPa (t <= 16 mm), Rm 360-510 MPa (3 to 100 mm); E 210 GPa and nu 0.3 as EN 1993-1-1",
        plausible: Plausible {
            youngs_modulus: (200_000.0, 215_000.0),
            poisson_ratio: (0.27, 0.30),
            yield_strength: (215.0, 235.0),
            ultimate_strength: (360.0, 510.0),
            density: (7.80, 7.87),
        },
        basis: "Minimum yield for the thinnest stock (t <= 16 mm) and minimum tensile strength.",
        verify: "Thicker stock has a lower minimum yield (225 / 215 MPa).",
    },
    Structural {
        name: "Steel S355",
        part_material: None,
        category: "Steel",
        density: 7.85,
        youngs_modulus: 210_000.0,
        poisson_ratio: 0.3,
        yield_strength: 355.0,
        ultimate_strength: 470.0,
        brittle: false,
        anisotropic: false,
        note: "Structural steel; yield for thickness up to 16 mm (345 MPa up to 40 mm, 335 MPa up to 63 mm).",
        source: "EN 10025-2: ReH min 355 MPa (t <= 16 mm), Rm 470-630 MPa (3 to 100 mm); E 210 GPa and nu 0.3 as EN 1993-1-1",
        plausible: Plausible {
            youngs_modulus: (200_000.0, 215_000.0),
            poisson_ratio: (0.27, 0.30),
            yield_strength: (315.0, 355.0),
            ultimate_strength: (470.0, 630.0),
            density: (7.80, 7.87),
        },
        basis: "Minimum yield for the thinnest stock (t <= 16 mm) and minimum tensile strength.",
        verify: "Thicker stock has a lower minimum yield (345 / 335 / 325 MPa).",
    },
    Structural {
        name: "Stainless steel 304",
        part_material: Some("Steel, Stainless 304"),
        category: "Steel",
        density: 8.0,
        youngs_modulus: 193_000.0,
        poisson_ratio: 0.29,
        yield_strength: 190.0,
        ultimate_strength: 500.0,
        brittle: false,
        anisotropic: false,
        note: "Annealed (1.4301). Cold-worked stock is much stronger.",
        source: "EN 10088-3 bar (Rp0.2 min 190, Rm 500-700); EN 10088-2 plate and strip (210-230, 520-750); ASTM A240 (205, 515); E 193-200 GPa",
        plausible: Plausible {
            youngs_modulus: (193_000.0, 200_000.0),
            poisson_ratio: (0.27, 0.30),
            yield_strength: (190.0, 230.0),
            ultimate_strength: (500.0, 750.0),
            density: (7.90, 8.00),
        },
        basis: "The lowest minimum of the products (bar, EN 10088-3) and the lower modulus.",
        verify: "Austenitic stainless has no sharp yield point; the 0.2 % proof stress is what is used.",
    },
    Structural {
        name: "Aluminium 6061-T6",
        part_material: Some("Aluminium 6061"),
        category: "Aluminium",
        density: 2.70,
        youngs_modulus: 68_900.0,
        poisson_ratio: 0.33,
        yield_strength: 240.0,
        ultimate_strength: 260.0,
        brittle: false,
        anisotropic: false,
        note: "Heat treated. Welding takes the strength near the weld down to about half.",
        source: "EN 755-2 extruded T6 (Rp0.2 min 240, Rm min 260); EN 485-2 / ASTM B209 sheet (240, 290); typical 276 / 310; E 68.9 GPa (EN 1999-1-1: 70 GPa)",
        plausible: Plausible {
            youngs_modulus: (68_300.0, 70_000.0),
            poisson_ratio: (0.32, 0.34),
            yield_strength: (240.0, 276.0),
            ultimate_strength: (260.0, 310.0),
            density: (2.70, 2.71),
        },
        basis: "Minimum values of the extruded bar, which are the lowest of the products.",
        verify: "Near a weld the strength falls to about half (heat-affected zone): not in the check.",
    },
    Structural {
        name: "Aluminium 5083",
        part_material: None,
        category: "Aluminium",
        density: 2.66,
        youngs_modulus: 70_000.0,
        poisson_ratio: 0.33,
        yield_strength: 125.0,
        ultimate_strength: 275.0,
        brittle: false,
        anisotropic: false,
        note: "Annealed (O / H111) plate; good for welding. H116 / H321 plate is stronger (Rp0.2 about 215 MPa).",
        source: "EN 485-2: O/H111 Rp0.2 min 125, Rm 275-350; H116 Rp0.2 min 215, Rm min 305; E 70-71 GPa",
        plausible: Plausible {
            youngs_modulus: (70_000.0, 72_000.0),
            poisson_ratio: (0.32, 0.34),
            yield_strength: (125.0, 215.0),
            ultimate_strength: (275.0, 350.0),
            density: (2.65, 2.67),
        },
        basis: "The soft temper (O / H111), the weakest, and the lower modulus.",
        verify: "",
    },
    Structural {
        name: "Brass",
        part_material: Some("Brass"),
        category: "Copper alloy",
        density: 8.5,
        youngs_modulus: 97_000.0,
        poisson_ratio: 0.34,
        yield_strength: 100.0,
        ultimate_strength: 300.0,
        brittle: false,
        anisotropic: false,
        note: "Brass of unknown temper (CuZn37 or free-cutting CW614N): the soft end. Half-hard and hard brass yields at 2 to 3 times this.",
        source: "EN 1652 CuZn37 R300 (Rm 300-370, soft); EN 12164 CW614N (Rm 360-500); E about 96-110 GPa",
        plausible: Plausible {
            youngs_modulus: (96_000.0, 110_000.0),
            poisson_ratio: (0.33, 0.35),
            yield_strength: (100.0, 350.0),
            ultimate_strength: (300.0, 500.0),
            density: (8.40, 8.50),
        },
        basis: "The soft temper (yield about 100 MPa) and the lower modulus of the two alloys.",
        verify: "The soft temper's proof stress is not a minimum of the standard (EN 1652 gives only a maximum for R300); 100 MPa is a hand-book figure. Choose a stronger value only with the temper known.",
    },
    Structural {
        name: "Copper",
        part_material: Some("Copper"),
        category: "Copper alloy",
        density: 8.94,
        youngs_modulus: 110_000.0,
        poisson_ratio: 0.34,
        yield_strength: 60.0,
        ultimate_strength: 220.0,
        brittle: false,
        anisotropic: false,
        note: "Soft (annealed) Cu-ETP. Hard-drawn copper yields far later (about 250 MPa).",
        source: "EN 1652 Cu-ETP R220 (Rm 220-260, soft); annealed proof stress about 60-70 MPa in hand-books; E 110-130 GPa",
        plausible: Plausible {
            youngs_modulus: (110_000.0, 130_000.0),
            poisson_ratio: (0.33, 0.36),
            yield_strength: (60.0, 250.0),
            ultimate_strength: (220.0, 360.0),
            density: (8.89, 8.94),
        },
        basis: "Annealed, the softest temper, and the lower modulus.",
        verify: "The annealed proof stress is a hand-book figure (EN 1652 gives only a maximum for R220).",
    },
    Structural {
        name: "Titanium Ti-6Al-4V",
        part_material: None,
        category: "Titanium",
        density: 4.43,
        youngs_modulus: 110_000.0,
        poisson_ratio: 0.34,
        yield_strength: 828.0,
        ultimate_strength: 895.0,
        brittle: false,
        anisotropic: false,
        note: "Grade 5, annealed.",
        source: "ASTM B265 grade 5: Rp0.2 min 828, Rm min 895 (typical 880 / 950); E 110-114 GPa",
        plausible: Plausible {
            youngs_modulus: (110_000.0, 120_000.0),
            poisson_ratio: (0.31, 0.35),
            yield_strength: (828.0, 950.0),
            ultimate_strength: (895.0, 1_000.0),
            density: (4.42, 4.43),
        },
        basis: "Minimum values of the standard and the lower modulus.",
        verify: "Printed (additive) Ti-6Al-4V differs with the process and the heat treatment.",
    },
    Structural {
        name: "Grey cast iron",
        part_material: None,
        category: "Cast iron",
        density: 7.2,
        youngs_modulus: 88_000.0,
        poisson_ratio: 0.26,
        yield_strength: 200.0,
        ultimate_strength: 200.0,
        brittle: true,
        anisotropic: false,
        note: "EN-GJL-200. Brittle, no yield point: the safety factor is taken against the tensile strength, and hand-books ask for 3 or more against it. Much stronger in compression (about 3 to 4 times).",
        source: "EN 1561 EN-GJL-200: Rm min 200 MPa (separately cast test bar), E 88-113 GPa, nu 0.26",
        plausible: Plausible {
            youngs_modulus: (78_000.0, 113_000.0),
            poisson_ratio: (0.24, 0.27),
            yield_strength: (150.0, 300.0),
            ultimate_strength: (150.0, 300.0),
            density: (7.05, 7.25),
        },
        basis: "Grade EN-GJL-200 (not 250), its minimum tensile strength, and the low end of its modulus.",
        verify: "The strength inside a casting falls with the wall thickness (thick walls well below 200 MPa); the grade of the part must be known. The status limits (2 for ok) are low for a brittle material.",
    },
    Structural {
        name: "PLA (printed)",
        part_material: Some("PLA"),
        category: "Printed plastic",
        density: 1.24,
        youngs_modulus: 2_300.0,
        poisson_ratio: 0.36,
        yield_strength: 25.0,
        ultimate_strength: 30.0,
        brittle: true,
        anisotropic: true,
        note: PRINTED,
        source: "Typical printed values across layers (about 15-40 MPa; 50-65 MPa along); E 2.0-3.5 GPa",
        plausible: Plausible {
            youngs_modulus: (2_000.0, 3_500.0),
            poisson_ratio: (0.33, 0.38),
            yield_strength: (15.0, 40.0),
            ultimate_strength: (20.0, 45.0),
            density: (1.24, 1.25),
        },
        basis: "Across the layers, low in the range.",
        verify: PRINTED_VERIFY,
    },
    Structural {
        name: "PETG (printed)",
        part_material: Some("PETG"),
        category: "Printed plastic",
        density: 1.27,
        youngs_modulus: 1_900.0,
        poisson_ratio: 0.38,
        yield_strength: 20.0,
        ultimate_strength: 25.0,
        brittle: true,
        anisotropic: true,
        note: PRINTED,
        source: "Typical printed values across layers (about 15-35 MPa; 45-50 MPa along); E 1.7-2.2 GPa",
        plausible: Plausible {
            youngs_modulus: (1_700.0, 2_200.0),
            poisson_ratio: (0.35, 0.40),
            yield_strength: (15.0, 35.0),
            ultimate_strength: (20.0, 40.0),
            density: (1.27, 1.29),
        },
        basis: "Across the layers, low in the range.",
        verify: PRINTED_VERIFY,
    },
    Structural {
        name: "ABS (printed)",
        part_material: Some("ABS"),
        category: "Printed plastic",
        density: 1.04,
        youngs_modulus: 1_800.0,
        poisson_ratio: 0.35,
        yield_strength: 15.0,
        ultimate_strength: 20.0,
        brittle: true,
        anisotropic: true,
        note: PRINTED,
        source: "Typical printed values across layers (about 10-30 MPa; 30-40 MPa along); E 1.6-2.4 GPa",
        plausible: Plausible {
            youngs_modulus: (1_600.0, 2_400.0),
            poisson_ratio: (0.33, 0.37),
            yield_strength: (10.0, 30.0),
            ultimate_strength: (15.0, 35.0),
            density: (1.03, 1.06),
        },
        basis: "Across the layers, low in the range (ABS layers part easily when cooled fast).",
        verify: PRINTED_VERIFY,
    },
    Structural {
        name: "Nylon (printed)",
        part_material: Some("Nylon 6/6"),
        category: "Printed plastic",
        density: 1.14,
        youngs_modulus: 1_200.0,
        poisson_ratio: 0.39,
        yield_strength: 20.0,
        ultimate_strength: 30.0,
        brittle: true,
        anisotropic: true,
        note: PRINTED,
        source: "Typical printed values across layers (about 15-40 MPa dry); E 1.0-2.5 GPa (damp nylon at the low end)",
        plausible: Plausible {
            youngs_modulus: (1_000.0, 2_500.0),
            poisson_ratio: (0.35, 0.42),
            yield_strength: (15.0, 40.0),
            ultimate_strength: (20.0, 50.0),
            density: (1.13, 1.15),
        },
        basis: "Across the layers, low in the range; the modulus of nylon that has taken up water.",
        verify: PRINTED_VERIFY,
    },
];

/// The structural material called `name` (as in this table), ignoring case.
pub fn by_name(name: &str) -> Option<&'static Structural> {
    let n = name.trim();
    STRUCTURAL.iter().find(|m| m.name.eq_ignore_ascii_case(n))
}

/// The structural material that stands for a material of the part library.
pub fn for_part_material(part_material: &str) -> Option<&'static Structural> {
    STRUCTURAL
        .iter()
        .find(|m| m.part_material == Some(part_material))
}

/// The names, in the order of the table.
pub fn names() -> Vec<&'static str> {
    STRUCTURAL.iter().map(|m| m.name).collect()
}

/// The row of a material in the table of `docs/ANALYSIS.md`: name, E, nu, yield, ultimate,
/// density, then the ranges and the basis. A test holds the document to these rows.
pub fn doc_row(m: &Structural) -> String {
    let p = &m.plausible;
    let r = |x: (f64, f64)| format!("{}-{}", x.0, x.1);
    format!(
        "| {} | {} | {} | {} | {} | {} | E {}; nu {}; yield {}; Rm {}; density {} | {} |",
        m.name,
        m.youngs_modulus,
        m.poisson_ratio,
        m.yield_strength,
        m.ultimate_strength,
        m.density,
        r(p.youngs_modulus),
        r(p.poisson_ratio),
        r(p.yield_strength),
        r(p.ultimate_strength),
        r(p.density),
        m.basis,
    )
}
