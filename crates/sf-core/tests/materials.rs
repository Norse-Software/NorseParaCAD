#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The material library against the old program's own (`oracle/materials.json`), and how the
//! colour of a part is read from what it says.

use serde_json::Value;
use sf_core::materials::*;

fn oracle() -> Value {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../oracle/materials.json");
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn every_built_in_material_and_appearance_is_the_old_programs() {
    let o = oracle();
    let mats = o["materials"].as_array().unwrap();
    assert_eq!(MATERIALS.len(), mats.len());
    for (m, w) in MATERIALS.iter().zip(mats) {
        assert_eq!(m.name, w["name"]);
        assert_eq!(m.category, w["category"]);
        assert_eq!(m.appearance, w["appearance"]);
        assert_eq!(m.notes, w["notes"]);
        for (got, key) in [
            (m.density, "density"),
            (m.youngs_modulus, "youngs_modulus"),
            (m.poisson_ratio, "poisson_ratio"),
            (m.yield_strength, "yield_strength"),
            (m.tensile_strength, "tensile_strength"),
            (m.thermal_expansion, "thermal_expansion"),
        ] {
            assert_eq!(got, w[key].as_f64().unwrap(), "{} {key}", m.name);
        }
    }
    let apps = o["appearances"].as_array().unwrap();
    assert_eq!(APPEARANCES.len(), apps.len());
    for (a, w) in APPEARANCES.iter().zip(apps) {
        assert_eq!(
            (a.name, a.category, a.colour),
            (
                w["name"].as_str().unwrap(),
                w["category"].as_str().unwrap(),
                w["colour"].as_str().unwrap()
            )
        );
        assert_eq!(
            (a.roughness, a.opacity),
            (
                w["roughness"].as_f64().unwrap(),
                w["opacity"].as_f64().unwrap()
            )
        );
        assert_eq!(a.metallic, w["metallic"].as_bool().unwrap());
    }
    assert_eq!(DEFAULT_DENSITY, o["default_density"].as_f64().unwrap());
}

#[test]
fn every_material_names_an_appearance_that_exists_and_the_names_are_not_repeated() {
    for m in MATERIALS {
        assert!(
            appearance(m.appearance).is_some(),
            "{} comes in {}",
            m.name,
            m.appearance
        );
        assert_eq!(
            MATERIALS.iter().filter(|x| x.name == m.name).count(),
            1,
            "{}",
            m.name
        );
    }
    for a in APPEARANCES {
        assert!(plain_colour(a.colour).is_some(), "{}", a.name);
        assert!((0.0..=1.0).contains(&a.roughness) && (0.0..=1.0).contains(&a.opacity));
    }
    assert_eq!(MATERIALS[0].name, "Generic");
}

#[test]
fn a_plain_colour_is_read_as_the_old_program_reads_it_and_mass_follows_density() {
    let o = oracle();
    for (text, want) in o["plain_colour"].as_object().unwrap() {
        assert_eq!(
            plain_colour(text).unwrap_or_default(),
            want.as_str().unwrap(),
            "{text:?}"
        );
    }
    for row in o["mass_of"].as_array().unwrap() {
        let (v, d, m) = (
            row[0].as_f64().unwrap(),
            row[1].as_f64().unwrap(),
            row[2].as_f64().unwrap(),
        );
        assert_eq!(mass_of(v, d), m);
    }
}

#[test]
fn a_part_is_drawn_in_the_colour_its_appearance_or_its_material_gives() {
    // a colour said as it is
    assert_eq!(colour_of("Generic", "#336699"), Some([0x33, 0x66, 0x99]));
    assert_eq!(colour_of("Steel, Mild", "#FFFFFF"), Some([255, 255, 255]));
    // a name in the library
    assert_eq!(colour_of("Generic", "Brass"), Some([0xc3, 0xa1, 0x5a]));
    // nothing said: the colour the material comes in; Generic is drawn a colour per body
    assert_eq!(colour_of("Steel, Mild", ""), Some([0x86, 0x8d, 0x95]));
    assert_eq!(colour_of("Generic", ""), None);
    // a name nobody knows is not a colour
    assert_eq!(colour_of("Generic", "Unobtainium"), None);
    assert_eq!(colour_of("Made-up material", ""), None);
}
