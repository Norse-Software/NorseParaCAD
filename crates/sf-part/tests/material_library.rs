#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The material library: built-in and own materials with properties, look and pattern, kept on
//! disk, given to a part (mass from density) and painted on a body or a face (an override that
//! changes no mass). Every expected number is worked by hand in the test, not by the code under
//! test: the block is 40 x 30 x 20 mm = 24 cm3, so 2700 kg/m3 weighs 24 cm3 x 2.7 g/cm3 = 64.8 g.

use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;

/// The tests share one library file, so they take turns.
fn lock() -> std::sync::MutexGuard<'static, ()> {
    static L: OnceLock<Mutex<()>> = OnceLock::new();
    let g = L
        .get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let file = std::env::temp_dir().join(format!("sf-materials-{}.json", std::process::id()));
    let _ = std::fs::remove_file(&file);
    sf_part::commands::materials::use_library_file(Some(file));
    g
}

fn library_file() -> PathBuf {
    sf_part::commands::materials::library_path()
}

fn setup() -> (CommandRegistry, Session) {
    sf_kernel::init();
    let mut r = CommandRegistry::new();
    register_core(&mut r);
    sf_io::commands::register(&mut r);
    sf_part::commands::register(&mut r);
    let mut s = Session::new();
    let v = r.call(&mut s, "part.new", json!({})).0;
    assert_eq!(v["ok"], json!(true), "{v}");
    let v = r
        .call(
            &mut s,
            "feature.add_primitive",
            json!({"kind": "box", "a": 40, "b": 30, "c": 20}),
        )
        .0;
    assert_eq!(v["ok"], json!(true), "{v}");
    (r, s)
}

fn run(r: &CommandRegistry, s: &mut Session, name: &str, args: Value) -> Value {
    r.call(s, name, args).0
}

fn ok(v: &Value) -> &Value {
    assert_eq!(v["ok"], json!(true), "{v}");
    &v["result"]
}

fn code(v: &Value) -> &str {
    assert_eq!(v["ok"], json!(false), "{v}");
    v["error"]["code"].as_str().unwrap()
}

fn alloy() -> Value {
    json!({
        "name": "Test alloy", "category": "Metal", "density_kg_m3": 2700.0,
        "youngs_modulus_gpa": 69.0, "poisson_ratio": 0.33, "yield_strength_mpa": 270.0,
        "tensile_strength_mpa": 310.0, "thermal_expansion": 23.0, "thermal_conductivity": 167.0,
        "specific_heat": 896.0, "colour": "#A0B0C0", "roughness": 0.3, "metallic": true,
        "pattern": "brushed", "pattern_scale_mm": 3.0, "notes": "typical values"
    })
}

#[test]
fn an_own_material_is_kept_on_disk_listed_read_back_and_deleted() {
    let _g = lock();
    let (r, mut s) = setup();
    assert!(
        ok(&run(&r, &mut s, "material.user_list", json!({})))["materials"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    let saved = run(&r, &mut s, "material.save", alloy());
    assert_eq!(ok(&saved)["replaced"], false);
    // the file itself says it, with the colour in lower case
    let text = std::fs::read_to_string(library_file()).unwrap();
    let file: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(file["materials"][0]["name"], "Test alloy");
    assert_eq!(file["materials"][0]["density_kg_m3"], 2700.0);
    assert_eq!(file["materials"][0]["colour"], "#a0b0c0");
    // saving again under the name replaces, it does not add
    let mut again = alloy();
    again["density_kg_m3"] = json!(2710.0);
    assert_eq!(
        ok(&run(&r, &mut s, "material.save", again))["replaced"],
        true
    );
    let got = ok(&run(
        &r,
        &mut s,
        "material.get",
        json!({"name": "Test alloy"}),
    ))
    .clone();
    assert_eq!(got["density_kg_m3"], 2710.0);
    assert_eq!(got["density_g_per_cm3"], 2.71);
    assert_eq!(got["thermal_conductivity"], 167.0);
    assert_eq!(got["source"], "user");
    // material.list carries it after the library's, with its source
    let all = ok(&run(&r, &mut s, "material.list", json!({})))["materials"].clone();
    let own = all
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["name"] == "Test alloy")
        .unwrap();
    assert_eq!(own["source"], "user");
    ok(&run(
        &r,
        &mut s,
        "material.delete",
        json!({"name": "Test alloy"}),
    ));
    let text = std::fs::read_to_string(library_file()).unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&text).unwrap()["materials"],
        json!([])
    );
    assert_eq!(
        code(&run(
            &r,
            &mut s,
            "material.get",
            json!({"name": "Test alloy"})
        )),
        "unknown_material"
    );
}

#[test]
fn a_material_that_makes_no_sense_is_refused_with_a_reason() {
    let _g = lock();
    let (r, mut s) = setup();
    for (field, value) in [
        ("density_kg_m3", json!(0.0)),
        ("density_kg_m3", json!(30000.0)),
        ("poisson_ratio", json!(0.5)),
        ("colour", json!("blue")),
        ("roughness", json!(1.5)),
        ("pattern", json!("zebra")),
        ("name", json!("  ")),
        ("name", json!("Oak")),
        ("youngs_modulus_gpa", json!(-3.0)),
    ] {
        let mut m = alloy();
        m[field] = value.clone();
        assert_eq!(
            code(&run(&r, &mut s, "material.save", m)),
            "invalid_input",
            "{field} = {value}"
        );
    }
    assert!(!library_file().exists(), "nothing was kept");
    // the library's own materials cannot be deleted
    assert_eq!(
        code(&run(&r, &mut s, "material.delete", json!({"name": "Oak"}))),
        "unknown_material"
    );
}

#[test]
fn a_part_made_of_an_own_material_weighs_volume_times_density() {
    let _g = lock();
    let (r, mut s) = setup();
    ok(&run(&r, &mut s, "material.save", alloy()));
    let set = run(
        &r,
        &mut s,
        "part.set_material",
        json!({"material": "Test alloy"}),
    );
    // 2700 kg/m3 is 2.7 g/cm3
    assert_eq!(ok(&set)["density_g_per_cm3"], 2.7);
    // 24 cm3 x 2.7 g/cm3 = 64.8 g
    let m = ok(&run(&r, &mut s, "part.measure", json!({}))).clone();
    let g = m["bodies"][0]["mass_g"].as_f64().unwrap();
    assert!((g - 64.8).abs() < 1e-6, "{g}");
    // the mass command says the same in kilograms
    let mass = ok(&run(&r, &mut s, "material.mass", json!({}))).clone();
    let kg = mass["total_mass_kg"].as_f64().unwrap();
    assert!((kg - 0.0648).abs() < 1e-9, "{kg}");
    assert_eq!(mass["density_kg_m3"], 2700.0);
    // the helper other crates call
    let api = sf_part::commands::materials::mass_kg(24000.0, 2700.0);
    assert!((api - 0.0648).abs() < 1e-12, "{api}");
}

#[test]
fn the_look_of_an_own_material_reaches_the_part_and_a_painted_face_wins_without_a_gram() {
    let _g = lock();
    let (r, mut s) = setup();
    ok(&run(&r, &mut s, "material.save", alloy()));
    ok(&run(
        &r,
        &mut s,
        "part.set_material",
        json!({"material": "Test alloy"}),
    ));
    let e = ok(&run(&r, &mut s, "part.surfaces", json!({})))["part"]["effective"].clone();
    // #a0b0c0 is 160, 176, 192; roughness 0.3 is gloss 0.7
    assert_eq!(e["colour"], json!([160, 176, 192]));
    assert!((e["gloss"].as_f64().unwrap() - 0.7).abs() < 1e-9);
    assert_eq!(e["metallic"], 1.0);
    assert_eq!(e["pattern"], "brushed");
    assert_eq!(e["pattern_scale_mm"], 3.0);
    // a library material has a pattern too: wood grain on wood, none on mild steel
    ok(&run(
        &r,
        &mut s,
        "part.set_material",
        json!({"material": "Oak"}),
    ));
    let e = ok(&run(&r, &mut s, "part.surfaces", json!({})))["part"]["effective"].clone();
    assert_eq!(e["pattern"], "wood_grain");
    ok(&run(
        &r,
        &mut s,
        "part.set_material",
        json!({"material": "Steel, Mild"}),
    ));
    let e = ok(&run(&r, &mut s, "part.surfaces", json!({})))["part"]["effective"].clone();
    assert_eq!(e["pattern"], "none");
    // the top face painted with the look of the own material: only that face changes
    let before = ok(&run(&r, &mut s, "part.measure", json!({})))["bodies"][0]["mass_g"].clone();
    ok(&run(
        &r,
        &mut s,
        "part.set_surface",
        json!({"face": {"near": [20, 15, 20]}, "material": "Test alloy"}),
    ));
    let faces = ok(&run(&r, &mut s, "part.surfaces", json!({})))["faces"].clone();
    let f = &faces[0]["effective"];
    assert_eq!(f["colour"], json!([160, 176, 192]));
    assert_eq!(f["pattern"], "brushed");
    assert_eq!(f["source"], "face");
    let all = run(&r, &mut s, "part.surfaces", json!({}));
    let body = &ok(&all)["bodies"][0]["effective"];
    assert_eq!(body["pattern"], "none", "the body is not painted");
    let after = ok(&run(&r, &mut s, "part.measure", json!({})))["bodies"][0]["mass_g"].clone();
    assert_eq!(before, after, "an appearance override changes no mass");
    // an explicit pattern wins over the material's, and a made-up one is refused
    ok(&run(
        &r,
        &mut s,
        "part.set_surface",
        json!({"face": {"near": [20, 15, 20]}, "material": "Test alloy", "pattern": "checker", "pattern_scale_mm": 5.0}),
    ));
    let f = ok(&run(&r, &mut s, "part.surfaces", json!({})))["faces"][0]["effective"].clone();
    assert_eq!(
        (f["pattern"].as_str(), f["pattern_scale_mm"].as_f64()),
        (Some("checker"), Some(5.0))
    );
    assert_eq!(
        code(&run(
            &r,
            &mut s,
            "part.set_surface",
            json!({"body": "*", "pattern": "zebra"})
        )),
        "invalid_input"
    );
    assert_eq!(
        code(&run(
            &r,
            &mut s,
            "part.set_surface",
            json!({"body": "*", "material": "Nothing"})
        )),
        "unknown_material"
    );
}

#[test]
fn deleting_a_material_leaves_the_part_with_its_name_and_density() {
    let _g = lock();
    let (r, mut s) = setup();
    ok(&run(&r, &mut s, "material.save", alloy()));
    ok(&run(
        &r,
        &mut s,
        "part.set_material",
        json!({"material": "Test alloy"}),
    ));
    ok(&run(
        &r,
        &mut s,
        "material.delete",
        json!({"name": "Test alloy"}),
    ));
    let m = ok(&run(&r, &mut s, "part.measure", json!({}))).clone();
    assert!((m["bodies"][0]["mass_g"].as_f64().unwrap() - 64.8).abs() < 1e-6);
    let e = ok(&run(&r, &mut s, "part.surfaces", json!({})))["part"]["effective"].clone();
    assert_eq!(e["pattern"], "none");
}
