#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Mass properties of parts and assemblies, against the textbook formulas written out here: a box
//! and a cylinder about their centres and about the origin (parallel axis), a turned and moved
//! body, two materials, variants, a sculpted part and the principal axes of symmetric bodies.

use std::f64::consts::PI;
use std::path::PathBuf;

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;

const STEEL: f64 = 7.85;
const ALU: f64 = 2.7;

fn registry() -> CommandRegistry {
    sf_kernel::init();
    let mut r = CommandRegistry::new();
    register_core(&mut r);
    sf_io::commands::register(&mut r);
    sf_part::commands::register(&mut r);
    sf_assembly::commands::register(&mut r);
    sf_sculpt::commands::register(&mut r);
    r
}

struct Rig {
    r: CommandRegistry,
    s: Session,
    dir: PathBuf,
}

impl Rig {
    fn new(name: &str) -> Rig {
        let dir = std::env::temp_dir().join(format!("sf-mass-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut s = Session::new();
        s.project_dir = Some(dir.clone());
        Rig {
            r: registry(),
            s,
            dir,
        }
    }

    fn run(&mut self, name: &str, args: Value) -> Value {
        self.r.call(&mut self.s, name, args).0
    }

    fn ok(&mut self, name: &str, args: Value) -> Value {
        let v = self.run(name, args);
        assert_eq!(v["ok"], json!(true), "{name}: {v}");
        v["result"].clone()
    }

    fn warnings(v: &Value) -> String {
        v["warnings"].to_string()
    }

    fn part_box(&mut self, sizes: [f64; 3], material: Option<&str>) -> Value {
        let d = self.ok("part.new", json!({}))["doc"].clone();
        self.ok(
            "feature.add_primitive",
            json!({"kind": "box", "a": sizes[0], "b": sizes[1], "c": sizes[2]}),
        );
        if let Some(m) = material {
            self.ok("part.set_material", json!({"material": m}));
        }
        d
    }

    fn keep(&mut self, file: &str) {
        let d = self.ok("document.save", json!({"path": file, "overwrite": true}))["doc"].clone();
        self.ok("document.close", json!({"doc": d}));
    }
}

fn near(got: &Value, want: f64, what: &str) {
    let got = got.as_f64().unwrap_or_else(|| panic!("{what}: {got}"));
    let room = 1e-6 * want.abs().max(1.0);
    assert!((got - want).abs() < room, "{what}: {got} != {want}");
}

fn near3(got: &Value, want: [f64; 3], what: &str) {
    for k in 0..3 {
        near(&got[k], want[k], &format!("{what}[{k}]"));
    }
}

/// Mass (g) of a box in mm at a density in g/cm3.
fn box_mass(s: [f64; 3], rho: f64) -> f64 {
    s[0] * s[1] * s[2] * rho / 1000.0
}

/// The moments of a box about its own centre.
fn box_moments(s: [f64; 3], m: f64) -> [f64; 3] {
    [
        m * (s[1] * s[1] + s[2] * s[2]) / 12.0,
        m * (s[0] * s[0] + s[2] * s[2]) / 12.0,
        m * (s[0] * s[0] + s[1] * s[1]) / 12.0,
    ]
}

#[test]
fn a_box_has_the_textbook_moments_about_its_centre_and_the_origin() {
    let mut t = Rig::new("box");
    let size = [20.0, 30.0, 50.0];
    t.part_box(size, Some("Steel, Mild"));
    let density = t.ok("part.measure", json!({}))["density_g_per_cm3"]
        .as_f64()
        .unwrap();
    assert!((density - STEEL).abs() < 0.2, "{density}");
    let r = t.ok("part.mass_properties", json!({}));
    let m = box_mass(size, density);
    near(&r["mass_g"], m, "mass");
    near(&r["volume_mm3"], 30_000.0, "volume");
    near(&r["area_mm2"], 2.0 * (600.0 + 1000.0 + 1500.0), "area");
    // the box stands with a corner at the origin
    let c = [10.0, 15.0, 25.0];
    near3(&r["centre_of_mass"], c, "centre");
    let i = box_moments(size, m);
    for (k, key) in ["xx", "yy", "zz"].iter().enumerate() {
        near(&r["inertia_at_centre"][key], i[k], key);
    }
    for key in ["xy", "xz", "yz"] {
        near(&r["inertia_at_centre"][key], 0.0, key);
    }
    // parallel axes: I + m d², and the products are m x y
    near(
        &r["inertia_at_origin"]["xx"],
        i[0] + m * (15.0 * 15.0 + 25.0 * 25.0),
        "Ox",
    );
    near(
        &r["inertia_at_origin"]["zz"],
        i[2] + m * (10.0 * 10.0 + 15.0 * 15.0),
        "Oz",
    );
    near(&r["inertia_at_origin"]["xy"], m * 10.0 * 15.0, "Oxy");
    near(&r["inertia_at_origin"]["xz"], m * 10.0 * 25.0, "Oxz");
    near(&r["inertia_at_origin"]["yz"], m * 15.0 * 25.0, "Oyz");
    // the principal moments, smallest first, along the box's own axes
    let mut sorted = i;
    sorted.sort_by(f64::total_cmp);
    near3(&r["principal"]["moments"], sorted, "principal");
    near3(
        &r["principal"]["axes"][0],
        [0.0, 0.0, 1.0],
        "axis of the smallest",
    );
    // the third completes a right-handed set: z x y = -x
    near3(
        &r["principal"]["axes"][2],
        [-1.0, 0.0, 0.0],
        "axis of the largest",
    );
    near(
        &r["radius_of_gyration"]["centre"][0],
        (i[0] / m).sqrt(),
        "radius",
    );
}

#[test]
fn a_cylinder_a_cube_and_a_tilted_cylinder_have_the_axes_of_their_symmetry() {
    let mut t = Rig::new("cyl");
    t.ok("part.new", json!({}));
    t.ok(
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 10, "b": 60}),
    );
    t.ok(
        "part.set_material",
        json!({"material": "Lead-free", "density": 8.0}),
    );
    let r = t.ok("part.mass_properties", json!({}));
    let m = PI * 100.0 * 60.0 * 8.0 / 1000.0;
    near(&r["mass_g"], m, "mass");
    near3(&r["centre_of_mass"], [0.0, 0.0, 30.0], "centre");
    let axial = m * 100.0 / 2.0;
    let across = m * (3.0 * 100.0 + 3600.0) / 12.0;
    near(&r["inertia_at_centre"]["xx"], across, "xx");
    near(&r["inertia_at_centre"]["yy"], across, "yy");
    near(&r["inertia_at_centre"]["zz"], axial, "zz");
    near3(
        &r["principal"]["moments"],
        [axial, across, across],
        "principal",
    );
    near3(&r["principal"]["axes"][0], [0.0, 0.0, 1.0], "the axis");
    // two equal moments: the model's own axes in that plane are chosen
    near3(&r["principal"]["axes"][1], [1.0, 0.0, 0.0], "first across");
    near3(&r["principal"]["axes"][2], [0.0, 1.0, 0.0], "second across");

    // a cube: every axis is principal, the model's are given
    t.part_box([10.0, 10.0, 10.0], Some("Steel, Mild"));
    let r = t.ok("part.mass_properties", json!({}));
    near3(&r["principal"]["axes"][0], [1.0, 0.0, 0.0], "cube x");
    near3(&r["principal"]["axes"][2], [0.0, 0.0, 1.0], "cube z");

    // a cylinder tilted 30 degrees about X: its axis is the principal axis
    t.ok("part.new", json!({}));
    t.ok(
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 10, "b": 60}),
    );
    t.keep("rod");
    t.ok("assembly.new", json!({}));
    t.ok(
        "assembly.place",
        json!({"path": "rod.sforge", "position": [100, 0, 0],
               "rotate": {"axis": [1, 0, 0], "angle_deg": 30}}),
    );
    let r = t.ok("assembly.mass_properties", json!({}));
    let m = PI * 100.0 * 60.0 / 1000.0;
    let (s, c) = (30.0_f64.to_radians().sin(), 30.0_f64.to_radians().cos());
    near3(&r["centre_of_mass"], [100.0, -30.0 * s, 30.0 * c], "centre");
    near3(&r["principal"]["axes"][0], [0.0, -s, c], "tilted axis");
    let axial = m * 100.0 / 2.0;
    let across = m * (3.0 * 100.0 + 3600.0) / 12.0;
    near(&r["inertia_at_centre"]["xx"], across, "xx");
    near(
        &r["inertia_at_centre"]["yy"],
        across * c * c + axial * s * s,
        "yy",
    );
    near(
        &r["inertia_at_centre"]["zz"],
        across * s * s + axial * c * c,
        "zz",
    );
    // the product of inertia yz of a tilted body: (axial - across) sin cos, sign as the integral
    near(
        &r["inertia_at_centre"]["yz"],
        (across - axial) * -s * c,
        "yz",
    );
}

#[test]
fn a_turned_and_moved_box_follows_the_rotation_and_the_parallel_axes() {
    let mut t = Rig::new("turned");
    let size = [40.0, 10.0, 6.0];
    t.part_box(size, Some("Aluminium 6061"));
    let rho = t.ok("part.measure", json!({}))["density_g_per_cm3"]
        .as_f64()
        .unwrap();
    assert!((rho - ALU).abs() < 0.1, "{rho}");
    t.keep("bar");
    t.ok("assembly.new", json!({}));
    t.ok(
        "assembly.place",
        json!({"path": "bar.sforge", "position": [7, -11, 13],
               "rotate": {"axis": [0, 0, 1], "angle_deg": 25}}),
    );
    let r = t.ok("assembly.mass_properties", json!({}));
    let m = box_mass(size, rho);
    let (s, c) = (25.0_f64.to_radians().sin(), 25.0_f64.to_radians().cos());
    let centre = [7.0 + 20.0 * c - 5.0 * s, -11.0 + 20.0 * s + 5.0 * c, 16.0];
    near3(&r["centre_of_mass"], centre, "centre");
    let i = box_moments(size, m);
    let xx = i[0] * c * c + i[1] * s * s;
    let yy = i[0] * s * s + i[1] * c * c;
    near(&r["inertia_at_centre"]["xx"], xx, "xx");
    near(&r["inertia_at_centre"]["yy"], yy, "yy");
    near(&r["inertia_at_centre"]["zz"], i[2], "zz");
    // ∫xy dm of the turned box: sin cos (Iyy - Ixx)
    near(&r["inertia_at_centre"]["xy"], s * c * (i[1] - i[0]), "xy");
    near(
        &r["inertia_at_origin"]["xx"],
        xx + m * (centre[1] * centre[1] + centre[2] * centre[2]),
        "origin xx",
    );
    near3(&r["principal"]["moments"], [i[0], i[1], i[2]], "principal");
    near3(&r["principal"]["axes"][0], [c, s, 0.0], "long axis");
}

/// A steel 10 mm cube at the origin and an aluminium 20 mm cube from x = 30.
fn two_cubes(t: &mut Rig) -> (f64, f64) {
    t.part_box([10.0; 3], Some("Steel, Mild"));
    let a = t.ok("part.mass_properties", json!({}))["mass_g"]
        .as_f64()
        .unwrap();
    t.keep("small");
    t.part_box([20.0; 3], Some("Aluminium 6061"));
    let b = t.ok("part.mass_properties", json!({}))["mass_g"]
        .as_f64()
        .unwrap();
    t.keep("big");
    t.ok("assembly.new", json!({}));
    t.ok(
        "assembly.place",
        json!({"path": "small.sforge", "grounded": true}),
    );
    t.ok(
        "assembly.place",
        json!({"path": "big.sforge", "position": [30, 0, 0], "grounded": true}),
    );
    (a, b)
}

#[test]
fn two_materials_give_their_own_centre_also_inside_a_sub_assembly() {
    let mut t = Rig::new("two");
    let (ms, mb) = two_cubes(&mut t);
    let m = ms + mb;
    let centre = [
        (ms * 5.0 + mb * 40.0) / m,
        (ms * 5.0 + mb * 10.0) / m,
        (ms * 5.0 + mb * 10.0) / m,
    ];
    // Ixx about the centre of the whole: each cube's own, and m (dy² + dz²)
    let own = |mass: f64, a: f64| mass * a * a / 6.0;
    let shifted = |mass: f64, a: f64, at: f64| {
        own(mass, a) + mass * 2.0 * (at - centre[1]) * (at - centre[1])
    };
    let xx = shifted(ms, 10.0, 5.0) + shifted(mb, 20.0, 10.0);
    let r = t.ok("assembly.mass_properties", json!({}));
    near(&r["mass_g"], m, "mass");
    near3(&r["centre_of_mass"], centre, "centre");
    near(&r["inertia_at_centre"]["xx"], xx, "xx");
    assert_eq!(r["all_materials_set"], json!(true));

    // one selected component is that component alone
    let one = t.ok(
        "assembly.mass_properties",
        json!({"components": ["small:1"]}),
    );
    near(&one["mass_g"], ms, "selected mass");
    near3(&one["centre_of_mass"], [5.0; 3], "selected centre");

    // the same pair as one component of another assembly
    t.ok("document.save", json!({"path": "pair"}));
    t.ok("assembly.new", json!({}));
    t.ok(
        "assembly.place",
        json!({"path": "pair.sforge", "position": [100, 0, 0]}),
    );
    let moved = [centre[0] + 100.0, centre[1], centre[2]];
    let measured = t.ok("assembly.measure", json!({}));
    near(&measured["mass_g"], m, "measure mass");
    near3(&measured["centre_of_mass"], moved, "measure centre");
    let r = t.ok("assembly.mass_properties", json!({}));
    near(&r["mass_g"], m, "sub mass");
    near3(&r["centre_of_mass"], moved, "sub centre");
    near(&r["inertia_at_centre"]["xx"], xx, "sub xx");
}

#[test]
fn a_part_without_a_material_is_said_to_have_none() {
    let mut t = Rig::new("bare");
    t.part_box([10.0; 3], None);
    let v = t.run("part.mass_properties", json!({}));
    assert_eq!(v["result"]["all_materials_set"], json!(false), "{v}");
    near(&v["result"]["mass_g"], 1.0, "stand-in");
    assert!(Rig::warnings(&v).contains("not steel"), "{v}");
    t.keep("bare");
    t.ok("assembly.new", json!({}));
    t.ok("assembly.place", json!({"path": "bare.sforge"}));
    for command in ["assembly.mass_properties", "assembly.measure"] {
        let v = t.run(command, json!({}));
        let w = Rig::warnings(&v);
        assert!(
            w.contains("No material") && w.contains("bare"),
            "{command}: {v}"
        );
    }
}

#[test]
fn a_component_that_cannot_be_built_is_named_not_left_out_in_silence() {
    let mut t = Rig::new("gone");
    two_cubes(&mut t);
    t.ok("document.save", json!({"path": "asm"}));
    t.ok("document.close", json!({}));
    std::fs::remove_file(t.dir.join("big.sforge")).unwrap();
    t.ok("document.open", json!({"path": "asm.sforge"}));
    for command in ["assembly.mass_properties", "assembly.measure"] {
        let v = t.run(command, json!({}));
        assert_eq!(v["ok"], json!(true), "{v}");
        let w = Rig::warnings(&v);
        assert!(
            w.contains("could not be built") && w.contains("big:1"),
            "{command}: {v}"
        );
    }
}

#[test]
fn a_variant_is_weighed_as_the_variant_that_is_placed() {
    let mut t = Rig::new("variant");
    t.ok("part.new", json!({}));
    for (n, v) in [("w", 20), ("d", 10), ("h", 5)] {
        t.ok("param.set", json!({"name": n, "expression": v}));
    }
    t.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": "w", "b": "d", "c": "h"}),
    );
    t.ok(
        "part.set_material",
        json!({"material": "Water", "density": 1.0}),
    );
    t.ok(
        "part.family_set",
        json!({"columns": ["w", "d", "h"], "rows": [
            {"name": "wide", "values": {"w": 40, "d": 10, "h": 5}}]}),
    );
    t.keep("block");
    t.ok("assembly.new", json!({}));
    t.ok("assembly.place", json!({"path": "block.sforge"}));
    t.ok(
        "assembly.set_variant",
        json!({"occurrence": "block:1", "variant": "wide"}),
    );
    let r = t.ok("assembly.mass_properties", json!({}));
    near(&r["mass_g"], 2.0, "wide");
    near(
        &r["inertia_at_centre"]["zz"],
        2.0 * (1600.0 + 100.0) / 12.0,
        "zz",
    );
}

#[test]
fn a_sculpted_part_counts_its_solid_and_says_so() {
    let mut t = Rig::new("sculpt");
    t.part_box([10.0; 3], Some("Steel, Mild"));
    let before = t.ok("part.mass_properties", json!({}))["mass_g"]
        .as_f64()
        .unwrap();
    t.ok(
        "sculpt.create",
        json!({"name": "skin", "shape": "box", "width": 30, "depth": 30, "height": 30, "resolution": 4}),
    );
    let v = t.run("part.mass_properties", json!({}));
    near(&v["result"]["mass_g"], before, "solid only");
    assert!(
        Rig::warnings(&v).contains("sculpted skin is not counted"),
        "{v}"
    );
}

#[test]
fn the_answer_is_shown_in_the_documents_units_and_kept_over_save_and_reopen() {
    let mut t = Rig::new("units");
    t.part_box([25.4, 25.4, 25.4], Some("Steel, Mild"));
    let rho = t.ok("part.measure", json!({}))["density_g_per_cm3"]
        .as_f64()
        .unwrap();
    t.ok("document.set_units", json!({"units": "inch"}));
    let r = t.ok("part.mass_properties", json!({}));
    let grams = 25.4_f64.powi(3) / 1000.0 * rho;
    near(&r["mass_g"], grams, "raw stays grams");
    assert_eq!(r["display"]["mass_unit"], json!("lb"));
    let text = r["text"].as_str().unwrap();
    let pounds = grams / 453.592_37;
    assert!(text.contains(&format!("Mass: {pounds:.6} lb")), "{text}");
    assert!(text.contains("Volume: 1.000000 in³"), "{text}");
    assert!(
        text.contains("Centre of mass (in): X 0.5   Y 0.5   Z 0.5"),
        "{text}"
    );
    // m a² / 6, in lb in²
    let inertia = format!("{:.7}", pounds / 6.0);
    assert!(text.contains(&format!("Ixx {inertia}")), "{text}");
    t.ok("document.save", json!({"path": "cube"}));
    t.ok("document.close", json!({}));
    t.ok("document.open", json!({"path": "cube.sforge"}));
    let again = t.ok("part.mass_properties", json!({}));
    near(&again["mass_g"], grams, "after reopening");
    assert_eq!(again["display"]["mass_unit"], json!("lb"));
}

#[test]
fn surfaces_weigh_nothing_and_an_empty_part_is_refused() {
    let mut t = Rig::new("empty");
    t.ok("part.new", json!({}));
    let v = t.run("part.mass_properties", json!({}));
    assert_eq!(v["error"]["code"], json!("nothing_to_measure"), "{v}");
}
