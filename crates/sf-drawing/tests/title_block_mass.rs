#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The mass printed on a drawing, in the title block and in the parts list: a part with no
//! material (a new part is `Generic` at 1 g/cm3, a stand-in) gets no number, and an assembly
//! with such a part, or with a component that cannot be built, gets none either. With materials
//! both show the mass worked out here from the sizes and the densities.

use std::path::PathBuf;

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;
use sf_drawing::Item;

const PLATE_CM3: f64 = 40.0 * 30.0 * 10.0 / 1000.0;
const POST_CM3: f64 = 10.0 * 10.0 * 20.0 / 1000.0;

struct Bench {
    r: CommandRegistry,
    s: Session,
    dir: PathBuf,
}

impl Bench {
    /// plate.sforge and post.sforge, neither with a material.
    fn new(tag: &str) -> Bench {
        sf_kernel::init();
        let dir = std::env::temp_dir().join(format!("sf-tbmass-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut r = CommandRegistry::new();
        register_core(&mut r);
        sf_io::commands::register(&mut r);
        sf_part::commands::register(&mut r);
        sf_assembly::commands::register(&mut r);
        sf_drawing::commands::register(&mut r);
        let mut s = Session::new();
        s.project_dir = Some(dir.clone());
        let mut b = Bench { r, s, dir };
        for (file, a, b_, c) in [("plate", 40, 30, 10), ("post", 10, 10, 20)] {
            b.ok("part.new", json!({}));
            b.ok(
                "feature.add_primitive",
                json!({"kind": "box", "a": a, "b": b_, "c": c}),
            );
            b.ok("document.save", json!({"path": format!("{file}.sforge")}));
            b.ok("document.close", json!({}));
        }
        b
    }

    fn ok(&mut self, name: &str, args: Value) -> Value {
        let v = self.r.call(&mut self.s, name, args).0;
        assert_eq!(v["ok"], json!(true), "{name}: {v}");
        v["result"].clone()
    }

    fn set_material(&mut self, file: &str, material: &str) {
        self.ok("document.open", json!({"path": format!("{file}.sforge")}));
        self.ok("part.set_material", json!({"material": material}));
        self.ok("document.save", json!({}));
        self.ok("document.close", json!({}));
    }

    fn texts(&mut self) -> Vec<String> {
        let doc = self.s.active().unwrap().to_owned();
        sf_drawing::commands::active_sheet(&mut self.s, &doc)
            .unwrap()
            .0
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Text { text, .. } => Some(text.clone()),
                _ => None,
            })
            .collect()
    }

    fn says(&mut self, wanted: &str) -> bool {
        self.texts().iter().any(|t| t == wanted)
    }

    /// A drawing of a file with its view in the title block.
    fn drawing_of(&mut self, file: &str) -> Value {
        self.ok("drawing.new", json!({"title": "Sheet"}));
        self.ok(
            "drawing.add_view",
            json!({"kind": "base", "file": file, "orientation": "top", "scale": 1.0,
                   "at": [150, 150]}),
        )["view"]
            .clone()
    }

    /// A plate and a post, saved as pair.sforge.
    fn pair(&mut self) {
        self.ok("assembly.new", json!({}));
        self.ok("assembly.place", json!({"path": "plate.sforge"}));
        self.ok(
            "assembly.place",
            json!({"path": "post.sforge", "position": [100, 0, 0]}),
        );
        self.ok("document.save", json!({"path": "pair.sforge"}));
        self.ok("document.close", json!({}));
    }

    fn list_masses(&mut self, view: Value) -> Vec<String> {
        self.ok(
            "drawing.add_parts_list",
            json!({"view": view, "columns": ["item", "part_number", "mass"]}),
        );
        self.ok("drawing.info", json!({}))["sheets"][0]["parts_lists"][0]["rows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["mass"].as_str().unwrap().to_owned())
            .collect()
    }
}

#[test]
fn a_part_without_a_material_prints_no_mass() {
    let mut b = Bench::new("part");
    b.drawing_of("plate.sforge");
    assert!(b.says("no material"), "{:?}", b.texts());
    assert!(!b.says(&format!("{PLATE_CM3:.1} g")), "{:?}", b.texts());
    b.set_material("plate", "Steel, Mild");
    b.ok("drawing.update", json!({"all": true}));
    let steel = PLATE_CM3 * 7.85;
    assert!(b.says(&format!("{steel:.1} g")), "{:?}", b.texts());
    assert!(!b.says("no material"));
}

#[test]
fn an_assembly_with_a_bare_part_prints_no_total_and_marks_its_row() {
    let mut b = Bench::new("asm");
    b.set_material("plate", "Steel, Mild");
    b.pair();
    let view = b.drawing_of("pair.sforge");
    assert!(b.says("no material"), "{:?}", b.texts());
    let steel = PLATE_CM3 * 7.85;
    assert_eq!(
        b.list_masses(view),
        [format!("{steel:.1} g"), "no material".into()]
    );

    // with both materials the title block is the sum of the rows
    b.set_material("post", "Aluminium 6061");
    b.ok("drawing.update", json!({"all": true}));
    let view = b.drawing_of("pair.sforge");
    let alu = POST_CM3 * 2.7;
    assert!(b.says(&format!("{:.1} g", steel + alu)), "{:?}", b.texts());
    assert_eq!(
        b.list_masses(view),
        [format!("{steel:.1} g"), format!("{alu:.1} g")]
    );
}

#[test]
fn an_assembly_with_a_missing_part_prints_that_the_mass_is_unknown() {
    let mut b = Bench::new("gone");
    b.set_material("plate", "Steel, Mild");
    b.set_material("post", "Aluminium 6061");
    b.pair();
    std::fs::remove_file(b.dir.join("post.sforge")).unwrap();
    b.drawing_of("pair.sforge");
    assert!(b.says("unknown"), "{:?}", b.texts());
}
