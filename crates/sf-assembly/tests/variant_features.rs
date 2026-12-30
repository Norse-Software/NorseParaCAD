#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Variants that differ in more than sizes: one part file that is a plate without a hole in
//! steel and a plate with a hole in aluminium, on its own and placed several times in one
//! assembly; and an assembly whose variants leave components out. Volumes and masses are worked
//! out here: a plate is w x 30 x 10, a hole of diameter 8 takes pi x 16 x 10 out of it, a mass
//! is the volume in cm3 times the density.

use std::f64::consts::PI;
use std::path::PathBuf;

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;

const PLATE: f64 = 40.0 * 30.0 * 10.0;
const HOLE: f64 = PI * 16.0 * 10.0;
/// g/cm3, from the material library's own words: mild steel and aluminium 6061.
const STEEL: f64 = 7.85;
const ALU: f64 = 2.70;

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6 * b.abs().max(1.0)
}

struct Bench {
    r: CommandRegistry,
    s: Session,
    dir: PathBuf,
}

impl Bench {
    fn new(name: &str) -> Bench {
        sf_kernel::init();
        let mut r = CommandRegistry::new();
        register_core(&mut r);
        sf_io::commands::register(&mut r);
        sf_part::commands::register(&mut r);
        sf_assembly::commands::register(&mut r);
        let dir = std::env::temp_dir().join(format!("sf-varfeat-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut s = Session::new();
        s.project_dir = Some(dir.clone());
        Bench { r, s, dir }
    }

    fn run(&mut self, name: &str, args: Value) -> Value {
        self.r.call(&mut self.s, name, args).0
    }

    fn ok(&mut self, name: &str, args: Value) -> Value {
        let v = self.run(name, args);
        assert_eq!(v["ok"], json!(true), "{name}: {v}");
        v["result"].clone()
    }

    /// The code and the words of a refusal.
    fn err(&mut self, name: &str, args: Value) -> (String, String) {
        let v = self.run(name, args);
        assert_eq!(v["ok"], json!(false), "{name}: {v}");
        (
            v["error"]["code"].as_str().unwrap().to_owned(),
            v["error"]["message"].as_str().unwrap().to_owned(),
        )
    }

    /// The volume and the mass of the part in front.
    fn weigh(&mut self) -> (f64, f64) {
        let m = self.ok("part.measure", json!({}));
        (
            m["total_volume"].as_f64().unwrap(),
            m["bodies"][0]["mass_g"].as_f64().unwrap(),
        )
    }

    /// The model the part in front would be saved with.
    fn model(&mut self) -> serde_json::Map<String, Value> {
        self.s.entry(None).unwrap().1.doc.model.clone()
    }

    /// A plate w x 30 x 10 (w = 40) with a hole of diameter 8 through it; the ids of the
    /// hole's sketch and of the hole.
    fn plate(&mut self) -> (i64, i64) {
        self.ok("part.new", json!({}));
        self.ok("param.set", json!({"name": "w", "expression": 40}));
        self.ok(
            "feature.add_primitive",
            json!({"kind": "box", "a": "w", "b": 30, "c": 10}),
        );
        let sk = self.ok("sketch.new", json!({"plane": "XY"}))["sketch"].clone();
        self.ok(
            "sketch.add_circle",
            json!({"sketch": sk, "center": [20.0, 15.0], "radius": 1.0}),
        );
        let made = self.ok(
            "feature.add_hole",
            json!({"sketch_id": sk, "diameter": 8, "name": "Bolt hole"}),
        );
        assert_eq!(made["built"], json!(true), "{made}");
        let list = self.ok("part.family_list", json!({}))["part_features"].clone();
        let hole = list
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["type"] == "hole")
            .unwrap()["id"]
            .as_i64()
            .unwrap();
        (sk.as_i64().unwrap(), hole)
    }

    /// The table: `plain` (no hole, steel) and `drilled` (with the hole, aluminium).
    fn table(&mut self, hole: i64) -> Value {
        let key = hole.to_string();
        self.ok(
            "part.family_set",
            json!({"columns": ["w"], "features": [hole], "rows": [
                {"name": "plain", "values": {"w": 40}, "features": {&key: false}, "material": "Steel, Mild"},
                {"name": "drilled", "values": {"w": 40}, "features": {&key: true}, "material": "Aluminium 6061"}]}),
        )
    }

    fn save_and_close(&mut self, path: &str) {
        let doc = self.ok("document.save", json!({"path": path, "overwrite": true}))["doc"].clone();
        self.ok("document.close", json!({"doc": doc}));
    }

    /// plate.sforge on disk, with the table and `plain` active in the file.
    fn plate_file(&mut self) {
        let (_, hole) = self.plate();
        self.table(hole);
        self.ok("part.family_activate", json!({"variant": "plain"}));
        self.save_and_close("plate.sforge");
    }

    /// An assembly of plates, 100 mm apart: as the file has it, plain, drilled, drilled.
    fn four_plates(&mut self) -> Value {
        self.plate_file();
        let doc = self.ok("assembly.new", json!({}))["doc"].clone();
        for k in 0..4 {
            self.ok(
                "assembly.place",
                json!({"path": "plate.sforge", "position": [100 * k, 0, 0]}),
            );
        }
        for (o, v) in [
            ("plate:2", "plain"),
            ("plate:3", "drilled"),
            ("plate:4", "drilled"),
        ] {
            self.ok(
                "assembly.set_variant",
                json!({"occurrence": o, "variant": v}),
            );
        }
        doc
    }
}

#[test]
fn one_file_is_a_steel_plate_without_a_hole_and_an_aluminium_one_with() {
    let mut b = Bench::new("part");
    let (_, hole) = b.plate();
    let (v, _) = b.weigh();
    assert!(near(v, PLATE - HOLE), "{v}");
    let t = b.table(hole);
    assert_eq!(t["variants"], json!(["plain", "drilled"]));
    assert_eq!(t["family"]["features"], json!([hole]));
    assert_eq!(t["feature_columns"][0]["name"], "Bolt hole");
    assert_eq!(t["problems"], json!([]));

    let a = b.ok("part.family_activate", json!({"variant": "plain"}));
    assert_eq!(
        (&a["active"], &a["active_matches"]),
        (&json!("plain"), &json!(true))
    );
    let (v, m) = b.weigh();
    assert!(near(v, PLATE), "{v}");
    assert!(near(m, PLATE / 1000.0 * STEEL), "{m}");

    b.ok("part.family_activate", json!({"variant": "drilled"}));
    let (v, m) = b.weigh();
    assert!(near(v, PLATE - HOLE), "{v}");
    assert!(near(m, (PLATE - HOLE) / 1000.0 * ALU), "{m}");

    // one undo step takes the hole and the material back together, one redo brings them
    b.ok("session.undo", json!({}));
    let (v, m) = b.weigh();
    assert!(near(v, PLATE) && near(m, PLATE / 1000.0 * STEEL));
    b.ok("session.redo", json!({}));
    let (v, m) = b.weigh();
    assert!(near(v, PLATE - HOLE) && near(m, (PLATE - HOLE) / 1000.0 * ALU));

    // saved and opened again: the same table, the same part, and the other variant still works
    let before = b.ok("part.family_list", json!({}));
    b.save_and_close("plate.sforge");
    b.ok("document.open", json!({"path": "plate.sforge"}));
    let after = b.ok("part.family_list", json!({}));
    for k in ["family", "feature_columns", "active", "active_matches"] {
        assert_eq!(before[k], after[k], "{k}");
    }
    assert_eq!(after["active"], "drilled");
    let (v, _) = b.weigh();
    assert!(near(v, PLATE - HOLE));
    b.ok("part.family_activate", json!({"variant": "plain"}));
    let (v, m) = b.weigh();
    assert!(near(v, PLATE) && near(m, PLATE / 1000.0 * STEEL));

    // turning the hole on by hand, or another material, is noticed
    b.ok(
        "feature.suppress",
        json!({"feature": hole, "suppressed": false}),
    );
    let l = b.ok("part.family_list", json!({}));
    assert_eq!(l["active_matches"], json!(false));
    b.ok("part.family_activate", json!({"variant": "plain"}));
    b.ok("part.set_material", json!({"material": "Brass"}));
    let l = b.ok("part.family_list", json!({}));
    assert_eq!(l["active_matches"], json!(false));

    // what family_list says can be given back to family_set as it is
    let f = l["family"].clone();
    let again = b.ok(
        "part.family_set",
        json!({"columns": f["columns"], "features": f["features"], "rows": f["rows"]}),
    );
    assert_eq!(again["family"], f);
}

#[test]
fn a_feature_keeps_its_column_when_renamed_and_is_missed_when_deleted() {
    let mut b = Bench::new("ids");
    let (sketch, hole) = b.plate();
    b.table(hole);
    b.ok(
        "feature.update",
        json!({"feature": hole, "set": {"name": "Hole for M8"}}),
    );
    let l = b.ok("part.family_list", json!({}));
    assert_eq!(l["feature_columns"][0]["name"], "Hole for M8");
    b.ok("part.family_activate", json!({"variant": "plain"}));
    assert!(near(b.weigh().0, PLATE));
    b.ok("part.family_activate", json!({"variant": "drilled"}));
    assert!(near(b.weigh().0, PLATE - HOLE));

    // a hole left on over a sketch that is off: said for the variant, before and after
    let v = b.run(
        "part.family_set",
        json!({"features": [sketch], "rows": [
            {"name": "whole", "features": {sketch.to_string(): true}},
            {"name": "bare", "features": {sketch.to_string(): false}}]}),
    );
    assert_eq!(v["ok"], json!(true), "{v}");
    let p = v["result"]["problems"].as_array().unwrap();
    assert_eq!(p.len(), 1, "{p:?}");
    assert_eq!(p[0]["variant"], "bare");
    let said = p[0]["message"].as_str().unwrap();
    assert!(
        said.contains("Hole for M8") && said.contains("is off"),
        "{said}"
    );
    let a = b.run("part.family_activate", json!({"variant": "bare"}));
    let warned = a["warnings"].to_string();
    assert!(warned.contains("Hole for M8"), "{a}");
    assert!(!a["result"]["errors"].as_array().unwrap().is_empty(), "{a}");
    b.ok("part.family_activate", json!({"variant": "whole"}));

    // the hole is deleted: the variant that needs it is refused in words and nothing changes;
    // the one without it still works
    b.table(hole);
    b.ok("part.family_activate", json!({"variant": "plain"}));
    b.ok("feature.remove", json!({"feature": hole}));
    let l = b.ok("part.family_list", json!({}));
    assert_eq!(l["feature_columns"][0]["deleted"], json!(true));
    assert_eq!(l["feature_columns"][0]["name"], "Hole for M8");
    assert_eq!(l["problems"].as_array().unwrap().len(), 2, "{l}");
    let before = b.model();
    let (code, words) = b.err("part.family_activate", json!({"variant": "drilled"}));
    assert_eq!(code, "variant_not_possible");
    assert!(
        words.contains("Hole for M8") && words.contains("not in the part"),
        "{words}"
    );
    assert_eq!(b.model(), before);
    b.ok("part.family_activate", json!({"variant": "plain"}));
    assert!(near(b.weigh().0, PLATE));
}

#[test]
fn a_table_that_does_not_say_everything_is_refused() {
    let mut b = Bench::new("refused");
    let (_, hole) = b.plate();
    let k = hole.to_string();
    let before = b.model();
    for (args, word) in [
        // no tick for the hole
        (
            json!({"features": [hole], "rows": [{"name": "a"}]}),
            "does not say",
        ),
        // a feature that is not a column
        (
            json!({"columns": ["w"], "rows": [{"name": "a", "values": {"w": 1}, "features": {&k: true}}]}),
            "features",
        ),
        // named twice
        (
            json!({"features": [hole], "rows": [{"name": "a", "features": {&k: true, "Bolt hole": false}}]}),
            "twice",
        ),
        (
            json!({"features": [hole, "Bolt hole"], "rows": [{"name": "a", "features": {&k: true}}]}),
            "twice",
        ),
        // a feature that is not there
        (
            json!({"features": ["Nope"], "rows": [{"name": "a", "features": {"Nope": true}}]}),
            "Nope",
        ),
        // a material in one row only, one nobody knows, a density alone and a negative one
        (
            json!({"rows": [{"name": "a", "material": "Brass"}, {"name": "b"}]}),
            "every variant",
        ),
        (
            json!({"rows": [{"name": "a", "material": "Unobtainium"}]}),
            "Unobtainium",
        ),
        (
            json!({"columns": ["w"], "rows": [{"name": "a", "values": {"w": 1}, "density": 3}]}),
            "density",
        ),
        (
            json!({"rows": [{"name": "a", "material": "Mine", "density": -1}]}),
            "density",
        ),
        // nothing to differ in
        (json!({"rows": [{"name": "a"}]}), "at least one"),
    ] {
        let (_, words) = b.err("part.family_set", args.clone());
        assert!(words.contains(word), "{args}: {words}");
        assert_eq!(b.model(), before, "{args}");
    }
    // a material of one's own with its density, and no other column
    b.ok(
        "part.family_set",
        json!({"rows": [{"name": "a", "material": "Mine", "density": 3.5}], "activate": "a"}),
    );
    let (v, m) = b.weigh();
    assert!(near(m, v / 1000.0 * 3.5));
}

#[test]
fn a_table_of_sizes_is_kept_as_it_always_was_and_a_new_one_stops_an_older_program() {
    let mut b = Bench::new("file");
    let (_, hole) = b.plate();
    b.ok(
        "part.family_set",
        json!({"columns": ["w"], "rows": [{"name": "small", "values": {"w": 10}}], "activate": "small"}),
    );
    // written out by hand as the program before this kept it
    assert_eq!(
        b.model()["family"],
        json!({"columns": ["w"], "rows": [{"name": "small", "values": {"w": "10"}}], "active": "small"})
    );
    // a feature and a material are columns no parameter can be called: an older program looks
    // for a parameter of that name, finds none and refuses the variant
    b.table(hole);
    let f = b.model()["family"].clone();
    assert_eq!(
        f["columns"],
        json!(["w", format!("feature:{hole}"), "part:material"])
    );
    assert_eq!(f["rows"][0]["values"][format!("feature:{hole}")], "off");
    for name in [format!("feature:{hole}"), "part:material".to_owned()] {
        b.err("param.set", json!({"name": name, "expression": 1}));
    }
}

#[test]
fn an_assembly_keeps_the_variants_apart_in_bodies_masses_and_lists() {
    let mut b = Bench::new("assembly");
    let asm = b.four_plates();
    let steel = PLATE / 1000.0 * STEEL;
    let alu = (PLATE - HOLE) / 1000.0 * ALU;

    let m = b.ok("assembly.measure", json!({}));
    for (k, (v, g)) in [
        (PLATE, steel),
        (PLATE, steel),
        (PLATE - HOLE, alu),
        (PLATE - HOLE, alu),
    ]
    .into_iter()
    .enumerate()
    {
        let p = &m["parts"][k];
        assert!(near(p["volume"].as_f64().unwrap(), v), "{p}");
        assert!(near(p["mass_g"].as_f64().unwrap(), g), "{p}");
    }
    assert!(near(m["mass_g"].as_f64().unwrap(), 2.0 * steel + 2.0 * alu));
    // the centre of mass leans to the steel: each plate's own centre is at 20 + 100 k (the hole
    // is in its middle)
    let x = (steel * (20.0 + 120.0) + alu * (220.0 + 320.0)) / (2.0 * steel + 2.0 * alu);
    assert!(near(m["centre_of_mass"][0].as_f64().unwrap(), x), "{m}");

    // the parts list: the file's own, plain, and two drilled, each of its own material
    let rows = b.ok("assembly.bom", json!({"structured": true}));
    let said = |rows: &Value, qty: &str| -> Vec<(String, i64, String)> {
        rows.as_array()
            .unwrap()
            .iter()
            .map(|r| {
                (
                    r["part_number"].as_str().unwrap().to_owned(),
                    r[qty].as_i64().unwrap(),
                    r["material"].as_str().unwrap().to_owned(),
                )
            })
            .collect()
    };
    let want = [
        ("plate".to_owned(), 1, "Steel, Mild".to_owned()),
        ("plate [plain]".to_owned(), 1, "Steel, Mild".to_owned()),
        ("plate [drilled]".to_owned(), 2, "Aluminium 6061".to_owned()),
    ];
    assert_eq!(said(&rows["rows"], "quantity"), want);
    assert_eq!(said(&rows["structured_rows"], "quantity"), want);
    assert!(near(rows["rows"][2]["mass_g"].as_f64().unwrap(), alu));
    let t = b.ok("assembly.bom_table", json!({"view": "parts"}));
    let lines = t["rows"].clone();
    assert_eq!(said(&lines, "total"), want);
    assert!(near(lines[2]["unit_mass_g"].as_f64().unwrap(), alu), "{t}");
    assert!(
        near(lines[1]["unit_mass_g"].as_f64().unwrap(), steel),
        "{t}"
    );

    // a pin of diameter 6 and length 30 stood through the middle of a plain and a drilled plate
    b.ok("part.new", json!({}));
    b.ok(
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 3, "b": 30}),
    );
    b.save_and_close("pin.sforge");
    for x in [120, 220] {
        b.ok(
            "assembly.place",
            json!({"doc": asm, "path": "pin.sforge", "position": [x, 15, -10]}),
        );
    }
    let i = b.ok("assembly.interference", json!({"doc": asm}));
    let o = i["overlaps"].as_array().unwrap();
    assert_eq!(o.len(), 1, "{i}");
    assert_eq!(
        (&o[0]["a"], &o[0]["b"]),
        (&json!("plate:2"), &json!("pin:1"))
    );
    assert!(
        near(o[0]["volume"].as_f64().unwrap(), PI * 9.0 * 10.0),
        "{i}"
    );
    // the drilled one made plain: the second pin is in the way too; undo, and it is not
    b.ok(
        "assembly.set_variant",
        json!({"doc": asm, "occurrence": "plate:3", "variant": "plain"}),
    );
    let i = b.ok("assembly.interference", json!({"doc": asm}));
    assert_eq!(i["overlaps"].as_array().unwrap().len(), 2, "{i}");
    b.ok("session.undo", json!({}));
    let i = b.ok("assembly.interference", json!({"doc": asm}));
    assert_eq!(i["overlaps"].as_array().unwrap().len(), 1, "{i}");

    // the part file was never touched
    b.ok("document.open", json!({"path": "plate.sforge"}));
    assert_eq!(b.ok("part.family_list", json!({}))["active"], "plain");
}

#[test]
fn a_material_typed_in_the_properties_does_not_hide_the_variants_own() {
    let mut b = Bench::new("typed");
    let (_, hole) = b.plate();
    b.table(hole);
    b.ok("part.family_activate", json!({"variant": "plain"}));
    b.ok(
        "part.property_set",
        json!({"key": "Material", "value": "S235"}),
    );
    b.save_and_close("plate.sforge");
    b.ok("assembly.new", json!({}));
    b.ok("assembly.place", json!({"path": "plate.sforge"}));
    b.ok(
        "assembly.place",
        json!({"path": "plate.sforge", "position": [100, 0, 0]}),
    );
    b.ok(
        "assembly.set_variant",
        json!({"occurrence": "plate:2", "variant": "drilled"}),
    );
    let rows = b.ok("assembly.bom", json!({}))["rows"].clone();
    assert_eq!(rows[0]["material"], "S235");
    assert_eq!(rows[1]["material"], "Aluminium 6061");
}

#[test]
fn a_variant_that_does_not_build_says_so_in_the_assembly() {
    let mut b = Bench::new("notes");
    let (sketch, hole) = b.plate();
    b.ok(
        "part.family_set",
        json!({"features": [sketch, hole], "rows": [
            {"name": "good", "features": {sketch.to_string(): true, hole.to_string(): true}},
            {"name": "bad", "features": {sketch.to_string(): false, hole.to_string(): true}}]}),
    );
    b.save_and_close("plate.sforge");
    b.ok("assembly.new", json!({}));
    b.ok("assembly.place", json!({"path": "plate.sforge"}));
    let good = b.run(
        "assembly.set_variant",
        json!({"occurrence": "plate:1", "variant": "good"}),
    );
    assert_eq!(good["result"]["notes"], json!([]), "{good}");
    let bad = b.run(
        "assembly.set_variant",
        json!({"occurrence": "plate:1", "variant": "bad"}),
    );
    assert!(bad["warnings"].to_string().contains("Bolt hole"), "{bad}");
    // and again when the assembly is asked later, from the body that was kept
    let i = b.ok("assembly.info", json!({}));
    assert!(
        i["occurrences"][0]["variant_notes"]
            .to_string()
            .contains("Bolt hole"),
        "{i}"
    );
}

#[test]
fn the_variants_of_an_assembly_leave_components_out_where_it_is_placed() {
    let mut b = Bench::new("subasm");
    b.four_plates();
    // the box: two variants, one without the drilled plates and one with everything
    let set = |on: bool| json!({"plate:3": on, "plate:4": on});
    let v = b.ok(
        "assembly.family_set",
        json!({"components": ["plate:3", "plate:4"], "rows": [
            {"name": "short", "components": set(false)},
            {"name": "full", "components": set(true)}], "activate": "short"}),
    );
    assert_eq!(v["variants"], json!(["short", "full"]));
    assert_eq!(
        (&v["active"], &v["active_matches"]),
        (&json!("short"), &json!(true))
    );
    let volume = |b: &mut Bench| {
        b.ok("assembly.measure", json!({}))["volume"]
            .as_f64()
            .unwrap()
    };
    assert!(near(volume(&mut b), 2.0 * PLATE));
    b.ok("assembly.family_activate", json!({"variant": "full"}));
    assert!(near(volume(&mut b), 4.0 * PLATE - 2.0 * HOLE));
    b.ok("session.undo", json!({}));
    assert!(near(volume(&mut b), 2.0 * PLATE));
    // the name of a component is not what the table goes by
    b.ok(
        "assembly.set_component",
        json!({"occurrence": "plate:3", "name": "lid"}),
    );
    let l = b.ok("assembly.family_list", json!({}));
    assert_eq!(l["component_columns"][0]["name"], "lid");
    b.save_and_close("rack.sforge");
    b.ok("document.open", json!({"path": "rack.sforge"}));
    let again = b.ok("assembly.family_list", json!({}));
    assert_eq!(again["family"], l["family"]);
    let doc = b.ok("document.list", json!({}))["active"].clone();
    b.ok("document.close", json!({"doc": doc}));

    // placed twice in another: as the file has it (short), and full
    b.ok("assembly.new", json!({}));
    b.ok("assembly.place", json!({"path": "rack.sforge"}));
    b.ok(
        "assembly.place",
        json!({"path": "rack.sforge", "position": [0, 100, 0]}),
    );
    let listed = b.ok("assembly.variants", json!({"occurrence": "rack:2"}));
    assert_eq!(listed["variants"], json!(["short", "full"]));
    b.ok(
        "assembly.set_variant",
        json!({"occurrence": "rack:2", "variant": "full"}),
    );
    let steel = PLATE / 1000.0 * STEEL;
    let alu = (PLATE - HOLE) / 1000.0 * ALU;
    let m = b.ok("assembly.measure", json!({}));
    assert!(
        near(m["volume"].as_f64().unwrap(), 6.0 * PLATE - 2.0 * HOLE),
        "{m}"
    );
    assert!(
        near(m["parts"][0]["mass_g"].as_f64().unwrap(), 2.0 * steel),
        "{m}"
    );
    assert!(
        near(
            m["parts"][1]["mass_g"].as_f64().unwrap(),
            2.0 * steel + 2.0 * alu
        ),
        "{m}"
    );
    // all the parts, counted through both: the file's own twice, plain twice, drilled two
    let count = |rows: &Value, qty: &str| -> Vec<(String, i64)> {
        rows.as_array()
            .unwrap()
            .iter()
            .map(|r| {
                (
                    r["part_number"].as_str().unwrap().to_owned(),
                    r[qty].as_i64().unwrap(),
                )
            })
            .collect()
    };
    let want = [
        ("plate".to_owned(), 2),
        ("plate [plain]".to_owned(), 2),
        ("plate [drilled]".to_owned(), 2),
    ];
    let rows = b.ok("assembly.bom", json!({"recurse": true}))["rows"].clone();
    assert_eq!(count(&rows, "quantity"), want);
    // (each weighed as itself, not as the component of the open assembly with the same number)
    for (row, g) in rows.as_array().unwrap().iter().zip([steel, steel, alu]) {
        assert!(near(row["mass_g"].as_f64().unwrap(), g), "{row}");
    }
    // a sub-assembly weighs what its parts weigh
    let top = b.ok("assembly.bom", json!({}))["rows"].clone();
    assert!(
        near(top[1]["mass_g"].as_f64().unwrap(), 2.0 * steel + 2.0 * alu),
        "{top}"
    );
    let t = b.ok("assembly.bom_table", json!({"view": "parts"}));
    assert_eq!(count(&t["rows"], "total"), want);
    // below the top level a variant is weighed as what it is
    assert!(
        near(t["rows"][2]["unit_mass_g"].as_f64().unwrap(), alu),
        "{t}"
    );
    let s = b.ok("assembly.bom", json!({"structured": true}))["structured_rows"].clone();
    let items: Vec<&str> = s
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["item"].as_str().unwrap())
        .collect();
    assert_eq!(items, ["1", "1.1", "1.2", "2", "2.1", "2.2", "2.3"]);
    assert_eq!(s[3]["part_number"], "rack [full]");

    // what cannot be
    let (code, words) = b.err(
        "assembly.set_variant",
        json!({"occurrence": "rack:1", "variant": "tall"}),
    );
    assert_eq!(code, "unknown_variant", "{words}");
}

#[test]
fn a_component_taken_away_is_missed_by_the_variants_of_the_assembly() {
    let mut b = Bench::new("gone");
    b.four_plates();
    b.ok(
        "assembly.constrain",
        json!({"kind": "flush", "a": {"occurrence": "plate:1", "face": {"near": [20, 5, 10]}}, "b": {"occurrence": "plate:3", "face": {"near": [20, 5, 10]}}}),
    );
    let v = b.ok(
        "assembly.family_set",
        json!({"components": ["plate:3"], "rows": [
            {"name": "short", "components": {"plate:3": false}},
            {"name": "full", "components": {"plate:3": true}}]}),
    );
    // the constraint that loses its plate is spoken of
    assert_eq!(v["problems"].as_array().unwrap().len(), 1, "{v}");
    assert_eq!(v["problems"][0]["variant"], "short");
    b.ok("assembly.remove", json!({"occurrence": "plate:3"}));
    let l = b.ok("assembly.family_list", json!({}));
    assert_eq!(l["component_columns"][0]["deleted"], json!(true));
    let (code, words) = b.err("assembly.family_activate", json!({"variant": "full"}));
    assert_eq!(code, "variant_not_possible");
    assert!(words.contains("plate:3"), "{words}");
    b.ok("assembly.family_activate", json!({"variant": "short"}));
    for args in [
        json!({"rows": [{"name": "a", "components": {}}]}),
        json!({"components": ["plate:1"], "rows": [{"name": "a", "components": {}}]}),
        json!({"components": ["plate:1"], "rows": [{"name": "a", "components": {"plate:1": true, "plate:2": true}}]}),
        json!({"components": ["plate:1", "plate:1"], "rows": [{"name": "a", "components": {"plate:1": true}}]}),
    ] {
        b.err("assembly.family_set", args);
    }
    let none = b.ok("assembly.family_set", json!({"rows": []}));
    assert!(none["family"].is_null());
    let _ = &b.dir;
}

#[test]
fn a_catalogue_entry_is_not_made_of_variants_that_are_more_than_sizes() {
    let mut b = Bench::new("own");
    let (_, hole) = b.plate();
    b.table(hole);
    let folder = b.dir.join("cat").display().to_string();
    let (code, _) = b.err(
        "catalog.own_create",
        json!({"name": "Plate", "folder": folder}),
    );
    assert_eq!(code, "not_only_sizes");
    b.ok(
        "catalog.own_create",
        json!({"name": "Plate", "folder": folder, "columns": ["w"]}),
    );
}

#[test]
fn colours_levels_of_detail_and_step_products_follow_the_variant() {
    let mut b = Bench::new("looks");
    let asm = b.four_plates().as_str().unwrap().to_owned();
    let colour = |m: &str| sf_core::materials::colour_of(m, "");
    assert_ne!(colour("Steel, Mild"), colour("Aluminium 6061"));
    let seen = sf_assembly::commands::placed_colours(&mut b.s, Some(&asm)).unwrap();
    for (n, m) in [
        ("plate:1", "Steel, Mild"),
        ("plate:2", "Steel, Mild"),
        ("plate:3", "Aluminium 6061"),
    ] {
        let c = seen.iter().find(|c| c.0 == n).unwrap().1;
        assert_eq!(c, colour(m), "{n}");
    }
    // three products (the file's own, plain, drilled) and four instances
    let e = b.ok("assembly.export_step", json!({"path": "plates.step"}));
    assert_eq!(
        (&e["products"], &e["instances"]),
        (&json!(3), &json!(4)),
        "{e}"
    );
    let text = std::fs::read_to_string(b.dir.join("plates.step")).unwrap();
    assert!(text.contains("plate [drilled]") && text.contains("plate [plain]"));

    // simplified with the holes kept: each copy is drawn as its own variant, not as the first
    b.ok(
        "assembly.representation_create",
        json!({"kind": "lod", "name": "Light"}),
    );
    for c in ["plate:2", "plate:3"] {
        b.ok(
            "assembly.representation_set",
            json!({"kind": "lod", "name": "Light", "component": c, "level": "Simplified"}),
        );
    }
    b.ok(
        "assembly.representation_set",
        json!({"kind": "lod", "name": "Light", "hole_limit": 1}),
    );
    let bodies = sf_assembly::commands::placed_bodies(&mut b.s, Some(&asm)).unwrap();
    for (n, v) in [("plate:2", PLATE), ("plate:3", PLATE - HOLE)] {
        let s = &bodies.iter().find(|x| x.0 == n).unwrap().1;
        assert!(near(s.properties().unwrap().volume, v), "{n}");
    }
}
